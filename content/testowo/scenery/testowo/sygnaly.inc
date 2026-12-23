// Testowo: the signals, the routes and the stops
// CC0. Written by content/generator, change that instead.

// signals
include testowo/semafor.inc te_a_c1 -2.5 -0.12 220 0 end
node -1 0 none model -2.5 -0.12 220 0 testowo/tabliczka_c1.t3d none endmodel
include testowo/semafor.inc te_a_c2 2.5 -0.12 220 0 end
node -1 0 none model 2.5 -0.12 220 0 testowo/tabliczka_c2.t3d none endmodel
include testowo/semafor.inc te_a_d 2.5 -0.12 410 180 end
node -1 0 none model 2.5 -0.12 410 180 testowo/tabliczka_d.t3d none endmodel
include testowo/tarcza.inc te_a_tod -108.724 2.68 938.435 144.67 end
include testowo/manewrowa.inc te_a_tm1 2.5 -0.12 -200 180 end
include testowo/manewrowa.inc te_a_tm3 12.5 -0.12 -100 180 end
include testowo/tarcza.inc te_b_toa -457.725 6.34 1980.418 359.05 end
include testowo/semafor.inc te_b_a -465.225 4.42 2430.355 359.05 end
node -1 0 none model -465.225 4.42 2430.355 359.05 testowo/tabliczka_a.t3d none endmodel
include testowo/semafor.inc te_b_b1 -464.225 4.42 2670.405 179.05 end
node -1 0 none model -464.225 4.42 2670.405 179.05 testowo/tabliczka_b1.t3d none endmodel
include testowo/semafor.inc te_b_b2 -469.224 4.42 2670.322 179.05 end
node -1 0 none model -469.224 4.42 2670.322 179.05 testowo/tabliczka_b2.t3d none endmodel
include testowo/manewrowa.inc te_b_tm1 -476.057 4.42 3080.265 359.05 end
include testowo/manewrowa.inc te_b_tm2 -479.557 4.42 2990.194 359.05 end
include testowo/manewrowa.inc te_b_tm3 -484.39 4.42 2980.112 359.05 end

// cells which the sections write their state to: the second number is 1 with a train inside
node -1 0 te_a_iz1 memcell -4 1.2 -390 none 0 0 none endmemcell
node -1 0 te_a_it1 memcell -4 1.2 -211.7 none 0 0 none endmemcell
node -1 0 te_a_it2 memcell -4 1.2 -211.7 none 0 0 none endmemcell
node -1 0 te_a_iz2 memcell -4 1.2 220 none 0 0 none endmemcell
node -1 0 te_szlak_1 memcell -4 1.2 410 none 0 0 none endmemcell
node -1 0 te_prz_1 memcell -4 1.2 510 none 0 0 none endmemcell
node -1 0 te_prz_2 memcell -252.8 5.4 1107.6 none 0 0 none endmemcell
node -1 0 te_szlak_2 memcell -455.1 9.1 1730.4 none 0 0 none endmemcell
node -1 0 te_b_iz1 memcell -466.7 5.7 2430.3 none 0 0 none endmemcell
node -1 0 te_b_it1 memcell -470.7 5.7 2670.3 none 0 0 none endmemcell
node -1 0 te_b_it2 memcell -470.7 5.7 2670.3 none 0 0 none endmemcell
node -1 0 te_b_iz2 memcell -477.6 5.7 3080.2 none 0 0 none endmemcell
node -1 0 te_szlak memcell -333.6 6.4 1206.9 none 0 0 none endmemcell

// the points: _p for the straight track, _m for the other
event te_a_zwr1_p switch 0 te_a_zwr1 0 endevent
event te_a_zwr1_m switch 0 te_a_zwr1 1 endevent
node -1 0 none model 0 0.2 -290 180 testowo/naped.t3d none endmodel
event te_a_zwr2_p switch 0 te_a_zwr2 0 endevent
event te_a_zwr2_m switch 0 te_a_zwr2 1 endevent
node -1 0 none model 0 0.2 310 180 testowo/naped.t3d none endmodel
event te_a_zwr3_p switch 0 te_a_zwr3 0 endevent
event te_a_zwr3_m switch 0 te_a_zwr3 1 endevent
node -1 0 none model 5 0.2 -190 180 testowo/naped.t3d none endmodel
event te_b_zwr1_p switch 0 te_b_zwr1 0 endevent
event te_b_zwr1_m switch 0 te_b_zwr1 1 endevent
node -1 0 none model -465.225 4.74 2580.376 359.05 testowo/naped.t3d none endmodel
event te_b_zwr2_p switch 0 te_b_zwr2 0 endevent
event te_b_zwr2_m switch 0 te_b_zwr2 1 endevent
node -1 0 none model -475.224 4.74 3180.293 359.05 testowo/naped.t3d none endmodel
event te_b_zwr3_p switch 0 te_b_zwr3 0 endevent
event te_b_zwr3_m switch 0 te_b_zwr3 1 endevent
node -1 0 none model -478.557 4.74 3080.223 359.05 testowo/naped.t3d none endmodel

// routes
event te_a_wyjazd1 multiple 0 te_szlak te_a_zwr2_p te_a_c1_s5 condition memcompare * * 0 endevent
event te_a_wyjazd2 multiple 0 te_szlak te_a_zwr2_m te_a_c2_s13 condition memcompare * * 0 endevent
event te_a_wjazd multiple 0 te_a_it1 te_a_zwr2_p te_a_d_s5 te_a_tod_od2 else te_a_wjazd2 condition memcompare * * 0 endevent
event te_a_wjazd2 multiple 0 te_a_it2 te_a_zwr2_m te_a_d_s13 te_a_tod_od4 condition memcompare * * 0 endevent
event te_b_wyjazd1 multiple 0 te_szlak te_b_zwr1_p te_b_b1_s5 condition memcompare * * 0 endevent
event te_b_wyjazd2 multiple 0 te_szlak te_b_zwr1_m te_b_b2_s13 condition memcompare * * 0 endevent
event te_b_wjazd multiple 0 te_b_it1 te_b_zwr1_p te_b_a_s5 te_b_toa_od2 else te_b_wjazd2 condition memcompare * * 0 endevent
event te_b_wjazd2 multiple 0 te_b_it2 te_b_zwr1_m te_b_a_s13 te_b_toa_od4 condition memcompare * * 0 endevent

// a train behind a signal puts it back to stop
event te_a_iz2:busy multiple 0 none te_a_c1_s1 te_a_c2_s1 te_a_d_s1 te_a_tod_od1 endevent
event te_b_iz1:busy multiple 0 none te_b_b1_s1 te_b_b2_s1 te_b_a_s1 te_b_toa_od1 endevent

// shunting: the signals are cleared together and go back after three minutes
event te_a_manewry multiple 0 none te_a_tm1_ms2 te_a_tm3_ms2 te_a_manewry_koniec endevent
event te_a_manewry_koniec multiple 180 none te_a_tm1_ms1 te_a_tm3_ms1 endevent
event te_b_manewry multiple 0 none te_b_tm2_ms2 te_b_tm3_ms2 te_b_manewry_koniec endevent
event te_b_manewry_koniec multiple 180 none te_b_tm2_ms1 te_b_tm3_ms1 endevent

// where passenger trains stop; the last number says on which side the platform is: 1 left, 2 right
event te_a_w4_1 putvalues 0 none 0 0.38 90 PassengerStopPoint:Testowo 0 2 endevent
event te_a_w4_2 putvalues 0 none 0 0.38 -90 PassengerStopPoint:Testowo 0 1 endevent
event te_b_w4_1 putvalues 0 none -471.56 4.92 2960.32 PassengerStopPoint:Probowice 0 1 endevent
event te_b_w4_2 putvalues 0 none -469.06 4.92 2810.34 PassengerStopPoint:Probowice 0 2 endevent

// keys: with a digit the player sets the routes of the station he is at
node -1 0 te_a_wyjazd1_klawisz eventlauncher 0 0.2 60 450 1 0 te_a_wyjazd1 none end
node -1 0 te_a_wyjazd2_klawisz eventlauncher 0 0.2 60 450 2 0 te_a_wyjazd2 none end
node -1 0 te_a_manewry_klawisz eventlauncher 0 0.2 60 450 3 0 te_a_manewry none end
node -1 0 te_b_wyjazd1_klawisz eventlauncher -470.2 4.7 2880.3 450 1 0 te_b_wyjazd1 none end
node -1 0 te_b_wyjazd2_klawisz eventlauncher -470.2 4.7 2880.3 450 2 0 te_b_wyjazd2 none end
node -1 0 te_b_manewry_klawisz eventlauncher -470.2 4.7 2880.3 450 3 0 te_b_manewry none end

// the switches no route sets: 4 the far end of the loop, 5 the siding; with shift to the side track
node -1 0 te_a_zwr1_klawisz eventlauncher 0 0.2 60 450 4 0 te_a_zwr1_p te_a_zwr1_m end
node -1 0 te_a_zwr3_klawisz eventlauncher 0 0.2 60 450 5 0 te_a_zwr3_p te_a_zwr3_m end
node -1 0 te_b_zwr2_klawisz eventlauncher -470.2 4.7 2880.3 450 4 0 te_b_zwr2_p te_b_zwr2_m end
node -1 0 te_b_zwr3_klawisz eventlauncher -470.2 4.7 2880.3 450 5 0 te_b_zwr3_p te_b_zwr3_m end
