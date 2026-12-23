// Testowo: the level crossing
// CC0. Written by content/generator, change that instead.

// the barriers: one on each side of the track, on the right side of the road
node -1 0 te_prz_rogatka1 model -243.684 4.47 1095.465 50.85 testowo/rogatka.t3d none lights 0 0 endmodel
event te_prz_swiatla1_0 lights 0 te_prz_rogatka1 0 0 endevent
event te_prz_swiatla1_1 lights 0 te_prz_rogatka1 2 2 endevent
event te_prz_ramie1_dol animation 7 te_prz_rogatka1 rotate ramie 0 87 0 9 endevent
event te_prz_ramie1_gora animation 1 te_prz_rogatka1 rotate ramie 0 0 0 9 endevent
node -1 0 te_prz_rogatka2 model -240.528 4.47 1106.16 230.85 testowo/rogatka.t3d none lights 0 0 endmodel
event te_prz_swiatla2_0 lights 0 te_prz_rogatka2 0 0 endevent
event te_prz_swiatla2_1 lights 0 te_prz_rogatka2 2 2 endevent
event te_prz_ramie2_dol animation 7 te_prz_rogatka2 rotate ramie 0 87 0 9 endevent
event te_prz_ramie2_gora animation 1 te_prz_rogatka2 rotate ramie 0 0 0 9 endevent
node -1 0 none model -242.727 4.039 1091.28 320.85 testowo/szafa.t3d none endmodel
node 250 0 te_prz_dzwonek sound -242.7 6 1091.3 testowo/dzwonek_przejazdu endsound
event te_prz_dzwon_1 sound 0 te_prz_dzwonek -1 endevent
event te_prz_dzwon_0 sound 16 te_prz_dzwonek 0 endevent

// the state of the crossing; a train closes it from either side and opens it when it has passed
node -1 0 te_prz_stan memcell -246 5.4 1097.7 otwarty 0 0 none endmemcell
event te_prz_stan_z updatevalues 0 te_prz_stan zamkniety * * endevent
event te_prz_stan_o updatevalues 0 te_prz_stan otwarty * * endevent
event te_prz_zamknij multiple 0 te_prz_stan te_prz_stan_z te_prz_swiatla1_1 te_prz_swiatla2_1 te_prz_dzwon_1 te_prz_dzwon_0 te_prz_ramie1_dol te_prz_ramie2_dol condition memcompare otwarty * * endevent
event te_prz_otworz multiple 0 te_prz_stan te_prz_stan_o te_prz_ramie1_gora te_prz_ramie2_gora te_prz_swiatla1_0 te_prz_swiatla2_0 condition memcompare zamkniety * * endevent
event te_prz_1:busy multiple 0 te_prz_2 te_prz_zamknij condition memcompare * * 0 endevent
event te_prz_1:free multiple 0 none te_prz_otworz endevent
event te_prz_2:busy multiple 0 te_prz_1 te_prz_zamknij condition memcompare * * 0 endevent
event te_prz_2:free multiple 0 none te_prz_otworz endevent
