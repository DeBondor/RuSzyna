// SPDX-License-Identifier: MPL-2.0
//! Where the hosts are found by their codes.
//!
//! A code is too short to be the key of a host. But a second pair of keys follows from it, and under that one's public key the host
//! keeps a signed note in the public directory of iroh (pkarr): its real key, and the relay where it's to be found. Whoever knows the
//! code finds the note, and checks that the code is really the one of the key in it: so a note by somebody else who knows the code
//! leads to nobody. The addresses of the player aren't in the note, unless there is no relay.

use super::{NetConfig, OpenError, Reach};
use crate::code::SessionCode;
use iroh::address_lookup::{EndpointInfo, N0_DNS_PKARR_RELAY_PROD, PkarrError, PkarrRelayClient, UserData};
use iroh::endpoint::Endpoint;
use iroh::{EndpointAddr, EndpointId, SecretKey};
use std::time::Duration;

/// How long others may remember the note, s.
const REMEMBERED: u32 = 30;
const PATIENCE: Duration = Duration::from_secs(10);

/// The directory can't be asked, or has nothing under this code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LookupError {
    Unreachable,
    NotThere,
}

#[derive(Clone)]
pub(super) struct Directory {
    client: PkarrRelayClient,
}

impl Directory {
    /// None if there is none in this reach.
    pub fn new(config: &NetConfig, endpoint: &Endpoint) -> Result<Option<Self>, OpenError> {
        let url = match (&config.directory, config.reach) {
            (Some(url), _) => url.as_str(),
            (None, Reach::Internet) => N0_DNS_PKARR_RELAY_PROD,
            (None, _) => return Ok(None),
        };
        let resolver = endpoint.dns_resolver().map_err(OpenError::of)?.clone();
        let url = url.parse().map_err(OpenError::of)?;
        Ok(Some(Self {
            client: PkarrRelayClient::new(url, endpoint.tls_config().clone(), resolver),
        }))
    }

    /// Puts the note for a host there, or renews it.
    pub async fn publish(&self, code: SessionCode, host: &EndpointAddr) -> bool {
        let key = SecretKey::from_bytes(&code.rendezvous_seed());
        let mut info = EndpointInfo::new(key.public());
        let relay = host.relay_urls().next().cloned();
        if let Some(relay) = relay {
            info = info.with_relay_url(relay);
        } else {
            info = info.with_ip_addrs(host.ip_addrs().copied().collect());
        }
        let Ok(real) = UserData::try_from(host.id.to_string()) else {
            return false;
        };
        let Ok(note) = info
            .with_user_data(Some(real))
            .to_pkarr_signed_packet(&key, REMEMBERED)
        else {
            return false;
        };
        match tokio::time::timeout(PATIENCE, self.client.publish(&note)).await {
            Ok(Ok(())) => true,
            Ok(Err(error)) => {
                tracing::warn!(%error, "the code can't be published");
                false
            }
            Err(_) => false,
        }
    }

    /// Finds the host of a code.
    pub async fn look_up(&self, code: SessionCode) -> Result<EndpointAddr, LookupError> {
        let key = SecretKey::from_bytes(&code.rendezvous_seed()).public();
        let note = match tokio::time::timeout(PATIENCE, self.client.resolve(key)).await {
            Ok(Ok(note)) => note,
            Ok(Err(error)) if is_not_there(&error) => return Err(LookupError::NotThere),
            Ok(Err(error)) => {
                tracing::warn!(%error, "the directory can't be asked");
                return Err(LookupError::Unreachable);
            }
            Err(_) => return Err(LookupError::Unreachable),
        };
        let info = EndpointInfo::from_pkarr_signed_packet(&note).map_err(|_| LookupError::NotThere)?;
        let real: EndpointId = info
            .user_data()
            .and_then(|data| data.as_ref().parse().ok())
            .ok_or(LookupError::NotThere)?;
        // it takes some tenths of a second on purpose
        let bytes = *real.as_bytes();
        let belongs = tokio::task::spawn_blocking(move || code.belongs_to(&bytes))
            .await
            .unwrap_or(false);
        if !belongs {
            tracing::warn!("somebody else has put a note under this code");
            return Err(LookupError::NotThere);
        }
        Ok(EndpointAddr::from_parts(real, info.addrs().cloned()))
    }
}

/// The directory was asked, and has answered that there is nothing.
fn is_not_there(error: &(dyn std::error::Error + 'static)) -> bool {
    std::iter::successors(Some(error), |error| error.source())
        .filter_map(|error| error.downcast_ref::<PkarrError>())
        .any(|error| matches!(error, PkarrError::HttpRequest { status, .. } if status.as_u16() == 404))
}
