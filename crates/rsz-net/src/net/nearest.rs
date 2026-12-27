// SPDX-License-Identifier: MPL-2.0
//! Keeps a host at the relay which is nearest to it.
//!
//! iroh chooses a relay by a measurement over UDP, and some relays don't answer it for days though they carry everything else: on 27 December
//! 2026 all players of one evening in Poland met in America, at twice the way there and back, while the relay in Europe worked. And with
//! only some of them answering, iroh changes from one to another every minute.
//!
//! So the ways are measured here again, by how long a connection takes. If another relay is much nearer, the host keeps a small
//! connection through it to an endpoint of its own: as long as that lives the host is reached there, too, and the note in the directory
//! leads to it. The relay iroh has chosen stays, for it's needed to find the straight way.
//!
//! A relay of our own goes before all the public ones, however near they are, because these let little through.

use super::transport;
use iroh::endpoint::{Endpoint, presets};
use iroh::{EndpointAddr, RelayMap, RelayMode, RelayUrl};
use std::time::Duration;
use tokio::net::{TcpStream, lookup_host};
use tokio::sync::watch;
use tokio::time::{Instant, sleep, timeout};

const ALPN: &[u8] = b"ruszyna-near";
/// Between two looks at the relays.
const LOOK: Duration = Duration::from_secs(120);
/// The first look waits until iroh has chosen, at most this long.
const CHOICE: Duration = Duration::from_secs(10);
/// A relay which takes longer to answer is none.
const ANSWER: Duration = Duration::from_secs(2);
const TRIES: usize = 3;
/// Another relay has to be so many times nearer to be worth it.
const MUCH: f64 = 1.5;

/// The relay of a host which is as near as it gets, if iroh hasn't chosen it.
pub(super) type Near = watch::Receiver<Option<RelayUrl>>;

/// How long a connection to a relay takes. None if there is none.
async fn way_to(relay: &RelayUrl) -> Option<Duration> {
    let name = relay.host_str()?.trim_end_matches('.');
    let port = relay.port_or_known_default()?;
    let mut places = timeout(ANSWER, lookup_host((name, port))).await.ok()?.ok()?;
    let place = places.find(|place| place.is_ipv4())?;
    let mut best = None;
    for _ in 0..TRIES {
        let begin = Instant::now();
        timeout(ANSWER, TcpStream::connect(place)).await.ok()?.ok()?;
        let took = begin.elapsed();
        best = Some(best.map_or(took, |best: Duration| best.min(took)));
    }
    best
}

/// The relay which is much better than the chosen one: ours before the others, and then by how long the ways are. One which doesn't answer
/// is far away.
fn better(
    ways: &[(RelayUrl, Option<Duration>)],
    ours: &[RelayUrl],
    chosen: Option<&RelayUrl>,
) -> Option<RelayUrl> {
    let known = || ways.iter().filter_map(|(relay, way)| Some((relay, (*way)?)));
    let is_ours = |relay: &RelayUrl| ours.contains(relay);
    let nearest = known()
        .filter(|(relay, _)| is_ours(relay))
        .min_by_key(|(_, way)| *way);
    let (nearest, way) = nearest.or_else(|| known().min_by_key(|(_, way)| *way))?;
    if is_ours(nearest) && !chosen.is_some_and(is_ours) {
        return Some(nearest.clone());
    }
    let own = ways
        .iter()
        .find(|(relay, _)| Some(relay) == chosen)
        .and_then(|(_, way)| *way);
    let is_near = Some(nearest) == chosen || own.is_some_and(|own| own < way.mul_f64(MUCH));
    (!is_near).then(|| nearest.clone())
}

async fn look(host: &Endpoint, ours: &[RelayUrl]) -> Option<RelayUrl> {
    let mut asked = tokio::task::JoinSet::new();
    let public = iroh::defaults::prod::default_relay_map().urls::<Vec<_>>();
    for relay in public.into_iter().chain(ours.iter().cloned()) {
        asked.spawn(async move {
            let way = way_to(&relay).await;
            (relay, way)
        });
    }
    let ways = asked.join_all().await;
    let better = better(&ways, ours, host.addr().relay_urls().next());
    if let Some(relay) = &better {
        tracing::info!(%relay, ?ways, "another relay is much better than the chosen one");
    }
    better
}

/// Keeps the host at a relay, until that breaks or it isn't much nearer any more.
async fn stay(
    host: &Endpoint,
    ours: &[RelayUrl],
    relay: RelayUrl,
    near: &watch::Sender<Option<RelayUrl>>,
) -> Option<()> {
    let anchor = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Custom(RelayMap::from(relay.clone())))
        .clear_ip_transports()
        .clear_address_lookup()
        .transport_config(transport())
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .ok()?;
    let held = async {
        timeout(CHOICE, anchor.online()).await.ok()?;
        let address = EndpointAddr::new(anchor.id()).with_relay_url(relay.clone());
        let accept = async { anchor.accept().await?.await.ok() };
        let connect = async { host.connect(address, ALPN).await.ok() };
        let (_there, here) = timeout(CHOICE, async { tokio::join!(accept, connect) })
            .await
            .ok()?;
        let here = here?;
        near.send_replace(Some(relay.clone()));
        loop {
            tokio::select! {
                _ = here.closed() => return None,
                () = sleep(LOOK) => {}
            }
            if look(host, ours).await.as_ref() != Some(&relay) {
                return Some(());
            }
        }
    };
    let ended = held.await;
    near.send_replace(None);
    anchor.close().await;
    ended
}

/// Goes on as long as the host does.
pub(super) async fn stay_near(host: Endpoint, ours: Vec<RelayUrl>, near: watch::Sender<Option<RelayUrl>>) {
    let _late = timeout(CHOICE, host.online()).await;
    while !host.is_closed() {
        match look(&host, &ours).await {
            Some(relay) => {
                if stay(&host, &ours, relay, &near).await.is_none() && !host.is_closed() {
                    tracing::info!("the nearest relay doesn't hold");
                    sleep(LOOK / 4).await;
                }
            }
            None => sleep(LOOK).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relay_has_to_be_much_nearer() {
        let relay = |name: &str| -> RelayUrl { format!("https://{name}.example.org").parse().unwrap() };
        let ways = |own: Option<u64>| {
            let way = |way: u64| Some(Duration::from_millis(way));
            [
                (relay("far"), own.and_then(way)),
                (relay("near"), way(40)),
                (relay("silent"), None),
            ]
        };
        let (far, near) = (relay("far"), relay("near"));
        let nearer = |ways: &[_], chosen| better(ways, &[], chosen);
        assert_eq!(nearer(&ways(Some(110)), Some(&far)), Some(near.clone()));
        // not for a little, or it would go to and fro
        assert_eq!(nearer(&ways(Some(55)), Some(&far)), None);
        assert_eq!(nearer(&ways(Some(110)), Some(&near)), None);
        // the chosen one is gone, or there is none
        assert_eq!(nearer(&ways(None), Some(&far)), Some(near.clone()));
        assert_eq!(nearer(&ways(Some(110)), None), Some(near.clone()));
        assert_eq!(nearer(&[(far.clone(), None)], Some(&far)), None);
    }

    #[test]
    fn ours_goes_before_the_others() {
        let relay = |name: &str| -> RelayUrl { format!("https://{name}.example.org").parse().unwrap() };
        let (near, ours, other) = (relay("near"), relay("ours"), relay("other"));
        let own = [ours.clone(), other.clone()];
        let ways = |way: Option<u64>| {
            [
                (near.clone(), Some(Duration::from_millis(20))),
                (ours.clone(), way.map(Duration::from_millis)),
                (other.clone(), Some(Duration::from_millis(900))),
            ]
        };
        assert_eq!(better(&ways(Some(90)), &own, Some(&near)), Some(ours.clone()));
        assert_eq!(better(&ways(Some(90)), &own, Some(&ours)), None);
        // it's down: the other one of ours, and without any the near one is good enough
        assert_eq!(better(&ways(None), &own, Some(&near)), Some(other.clone()));
        assert_eq!(better(&ways(None)[..2], &own, Some(&near)), None);
        assert_eq!(better(&ways(Some(90)), &own, Some(&other)), Some(ours));
    }
}
