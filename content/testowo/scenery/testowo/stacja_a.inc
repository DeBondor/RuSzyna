// Testowo: station A, Testowo
// CC0. Written by content/generator, change that instead.

// the platform and what is on it
node -1 0 none model -1.7 0.2 -90 0 testowo/peron.t3d none endmodel
node -1 0 none model -1.7 0.2 -60 0 testowo/peron.t3d none endmodel
node -1 0 none model -1.7 0.2 -30 0 testowo/peron.t3d none endmodel
node -1 0 none model -1.7 0.2 0 0 testowo/peron.t3d none endmodel
node -1 0 none model -1.7 0.2 30 0 testowo/peron.t3d none endmodel
node -1 0 none model -1.7 0.2 60 0 testowo/peron.t3d none endmodel
node -1 0 none model -1.7 0.2 -90 0 testowo/peron_koniec.t3d none endmodel
node -1 0 none model -7 0.2 90 180 testowo/peron_koniec_2.t3d none endmodel
node -1 0 none model -7 0.93 -45 270 testowo/dworzec_testowo.t3d none endmodel
node -1 0 none model -6.6 0.93 -83 0 testowo/latarnia.t3d none lights 3 endmodel
node -1 0 none model -6.6 0.93 -64 0 testowo/latarnia.t3d none lights 3 endmodel
node -1 0 none model -6.6 0.93 -26 0 testowo/latarnia.t3d none lights 3 endmodel
node -1 0 none model -6.6 0.93 -7 0 testowo/latarnia.t3d none lights 3 endmodel
node -1 0 none model -6.6 0.93 50 0 testowo/latarnia.t3d none lights 3 endmodel
node -1 0 none model -6.6 0.93 69 0 testowo/latarnia.t3d none lights 3 endmodel
node -1 0 none model -6.6 0.93 88 0 testowo/latarnia.t3d none lights 3 endmodel
node -1 0 none model -6.5 0.93 -72 270 testowo/nazwa_testowo.t3d none endmodel
node -1 0 none model -6.5 0.93 -16 270 testowo/nazwa_testowo.t3d none endmodel
node -1 0 none model -6.5 0.93 44 270 testowo/nazwa_testowo.t3d none endmodel
node -1 0 none model -5.9 0.93 -78 270 testowo/lawka.t3d none endmodel
node -1 0 none model -6.2 0.93 -76.4 0 testowo/kosz.t3d none endmodel
node -1 0 none model -5.9 0.93 -60 270 testowo/lawka.t3d none endmodel
node -1 0 none model -6.2 0.93 -58.4 0 testowo/kosz.t3d none endmodel
node -1 0 none model -5.9 0.93 -10 270 testowo/lawka.t3d none endmodel
node -1 0 none model -6.2 0.93 -8.4 0 testowo/kosz.t3d none endmodel
node -1 0 none model -5.9 0.93 38 270 testowo/lawka.t3d none endmodel
node -1 0 none model -6.2 0.93 39.6 0 testowo/kosz.t3d none endmodel
node -1 0 none model -5.9 0.93 52 270 testowo/lawka.t3d none endmodel
node -1 0 none model -6.2 0.93 53.6 0 testowo/kosz.t3d none endmodel
node -1 0 none model -5 0.93 62 270 testowo/wiata.t3d none endmodel
node -1 0 none model -6.4 0.93 -31 270 testowo/tablica_rozklad.t3d none endmodel
node -1 0 none model -6.4 0.93 -58.5 0 testowo/tablica_wyjscie.t3d none endmodel
node -1 0 none model -6.4 0.93 -28 0 testowo/tablica_peron.t3d none endmodel
node -1 0 none model -2.4 0.93 89.5 0 testowo/w4.t3d none endmodel
node -1 0 none model -2.4 0.93 -89.5 180 testowo/w4.t3d none endmodel
node -1 0 none model 0 0.2 25 0 testowo/kladka.t3d none endmodel
node -1 0 none model -3.9 0.93 3 0 testowo/tablica_kladka.t3d none endmodel
node -1 0 none model -3 -0.12 -94 0 testowo/tablica_zakaz.t3d none endmodel

// the goods side
node -1 0 none model 13.7 -0.12 -50 90 testowo/magazyn.t3d none endmodel
node -1 0 none model 15 -0.12 -64 180 testowo/latarnia_ulica.t3d none endmodel
node -1 0 none model 15 -0.12 -34 180 testowo/latarnia_ulica.t3d none endmodel

// the crane: the sixth action of the scenery or a click lifts, the seventh or a click with shift turns it to the track and back
node -1 0 te_zuraw model 13.7 -0.12 -18 0 testowo/zuraw.t3d none endmodel
event te_zuraw_podnies animation 0 te_zuraw clip Podnoszenie 1 endevent
event te_zuraw_obrot1 animation 0.1 te_zuraw channel Obrot 3 endevent
event te_zuraw_obrot2 animation 0.2 te_zuraw channel Obrot 6 endevent
event te_zuraw_obrot3 animation 0.3 te_zuraw channel Obrot 9 endevent
event te_zuraw_obrot4 animation 0.4 te_zuraw channel Obrot 12 endevent
event te_zuraw_obrot5 animation 0.5 te_zuraw channel Obrot 15 endevent
event te_zuraw_obrot6 animation 0.6 te_zuraw channel Obrot 18 endevent
event te_zuraw_obrot7 animation 0.7 te_zuraw channel Obrot 21 endevent
event te_zuraw_obrot8 animation 0.8 te_zuraw channel Obrot 24 endevent
event te_zuraw_obrot9 animation 0.9 te_zuraw channel Obrot 27 endevent
event te_zuraw_obrot10 animation 1 te_zuraw channel Obrot 30 endevent
event te_zuraw_obrot11 animation 1.1 te_zuraw channel Obrot 33 endevent
event te_zuraw_obrot12 animation 1.2 te_zuraw channel Obrot 36 endevent
event te_zuraw_obrot13 animation 1.3 te_zuraw channel Obrot 39 endevent
event te_zuraw_obrot14 animation 1.4 te_zuraw channel Obrot 42 endevent
event te_zuraw_obrot15 animation 1.5 te_zuraw channel Obrot 45 endevent
event te_zuraw_obrot16 animation 1.6 te_zuraw channel Obrot 48 endevent
event te_zuraw_obrot17 animation 1.7 te_zuraw channel Obrot 51 endevent
event te_zuraw_obrot18 animation 1.8 te_zuraw channel Obrot 54 endevent
event te_zuraw_obrot19 animation 1.9 te_zuraw channel Obrot 57 endevent
event te_zuraw_obrot20 animation 2 te_zuraw channel Obrot 60 endevent
event te_zuraw_obrot21 animation 2.1 te_zuraw channel Obrot 63 endevent
event te_zuraw_obrot22 animation 2.2 te_zuraw channel Obrot 66 endevent
event te_zuraw_obrot23 animation 2.3 te_zuraw channel Obrot 69 endevent
event te_zuraw_obrot24 animation 2.4 te_zuraw channel Obrot 72 endevent
event te_zuraw_obrot25 animation 2.5 te_zuraw channel Obrot 75 endevent
event te_zuraw_obrot26 animation 2.6 te_zuraw channel Obrot 78 endevent
event te_zuraw_obrot27 animation 2.7 te_zuraw channel Obrot 81 endevent
event te_zuraw_obrot28 animation 2.8 te_zuraw channel Obrot 84 endevent
event te_zuraw_obrot29 animation 2.9 te_zuraw channel Obrot 87 endevent
event te_zuraw_obrot30 animation 3 te_zuraw channel Obrot 90 endevent
event te_zuraw_obrot31 animation 9.1 te_zuraw channel Obrot 87 endevent
event te_zuraw_obrot32 animation 9.2 te_zuraw channel Obrot 84 endevent
event te_zuraw_obrot33 animation 9.3 te_zuraw channel Obrot 81 endevent
event te_zuraw_obrot34 animation 9.4 te_zuraw channel Obrot 78 endevent
event te_zuraw_obrot35 animation 9.5 te_zuraw channel Obrot 75 endevent
event te_zuraw_obrot36 animation 9.6 te_zuraw channel Obrot 72 endevent
event te_zuraw_obrot37 animation 9.7 te_zuraw channel Obrot 69 endevent
event te_zuraw_obrot38 animation 9.8 te_zuraw channel Obrot 66 endevent
event te_zuraw_obrot39 animation 9.9 te_zuraw channel Obrot 63 endevent
event te_zuraw_obrot40 animation 10 te_zuraw channel Obrot 60 endevent
event te_zuraw_obrot41 animation 10.1 te_zuraw channel Obrot 57 endevent
event te_zuraw_obrot42 animation 10.2 te_zuraw channel Obrot 54 endevent
event te_zuraw_obrot43 animation 10.3 te_zuraw channel Obrot 51 endevent
event te_zuraw_obrot44 animation 10.4 te_zuraw channel Obrot 48 endevent
event te_zuraw_obrot45 animation 10.5 te_zuraw channel Obrot 45 endevent
event te_zuraw_obrot46 animation 10.6 te_zuraw channel Obrot 42 endevent
event te_zuraw_obrot47 animation 10.7 te_zuraw channel Obrot 39 endevent
event te_zuraw_obrot48 animation 10.8 te_zuraw channel Obrot 36 endevent
event te_zuraw_obrot49 animation 10.9 te_zuraw channel Obrot 33 endevent
event te_zuraw_obrot50 animation 11 te_zuraw channel Obrot 30 endevent
event te_zuraw_obrot51 animation 11.1 te_zuraw channel Obrot 27 endevent
event te_zuraw_obrot52 animation 11.2 te_zuraw channel Obrot 24 endevent
event te_zuraw_obrot53 animation 11.3 te_zuraw channel Obrot 21 endevent
event te_zuraw_obrot54 animation 11.4 te_zuraw channel Obrot 18 endevent
event te_zuraw_obrot55 animation 11.5 te_zuraw channel Obrot 15 endevent
event te_zuraw_obrot56 animation 11.6 te_zuraw channel Obrot 12 endevent
event te_zuraw_obrot57 animation 11.7 te_zuraw channel Obrot 9 endevent
event te_zuraw_obrot58 animation 11.8 te_zuraw channel Obrot 6 endevent
event te_zuraw_obrot59 animation 11.9 te_zuraw channel Obrot 3 endevent
event te_zuraw_obrot60 animation 12 te_zuraw channel Obrot 0 endevent
event te_zuraw_obroc multiple 0 none te_zuraw_obrot1 te_zuraw_obrot2 te_zuraw_obrot3 te_zuraw_obrot4 te_zuraw_obrot5 te_zuraw_obrot6 te_zuraw_obrot7 te_zuraw_obrot8 te_zuraw_obrot9 te_zuraw_obrot10 te_zuraw_obrot11 te_zuraw_obrot12 te_zuraw_obrot13 te_zuraw_obrot14 te_zuraw_obrot15 te_zuraw_obrot16 te_zuraw_obrot17 te_zuraw_obrot18 te_zuraw_obrot19 te_zuraw_obrot20 te_zuraw_obrot21 te_zuraw_obrot22 te_zuraw_obrot23 te_zuraw_obrot24 te_zuraw_obrot25 te_zuraw_obrot26 te_zuraw_obrot27 te_zuraw_obrot28 te_zuraw_obrot29 te_zuraw_obrot30 te_zuraw_obrot31 te_zuraw_obrot32 te_zuraw_obrot33 te_zuraw_obrot34 te_zuraw_obrot35 te_zuraw_obrot36 te_zuraw_obrot37 te_zuraw_obrot38 te_zuraw_obrot39 te_zuraw_obrot40 te_zuraw_obrot41 te_zuraw_obrot42 te_zuraw_obrot43 te_zuraw_obrot44 te_zuraw_obrot45 te_zuraw_obrot46 te_zuraw_obrot47 te_zuraw_obrot48 te_zuraw_obrot49 te_zuraw_obrot50 te_zuraw_obrot51 te_zuraw_obrot52 te_zuraw_obrot53 te_zuraw_obrot54 te_zuraw_obrot55 te_zuraw_obrot56 te_zuraw_obrot57 te_zuraw_obrot58 te_zuraw_obrot59 te_zuraw_obrot60 endevent
event keyctrl06 multiple 0 none te_zuraw_podnies endevent
event keyctrl07 multiple 0 none te_zuraw_obroc endevent
node -1 0 te_zuraw eventlauncher 13.7 -0.1 -18 5 none 0 te_zuraw_podnies te_zuraw_obroc end

// the streets and the houses
node -1 0 none model -31 -0.07 -90 270 testowo/dom_2.t3d none endmodel
node -1 0 none model -30 -0.07 -50 270 testowo/dom_5.t3d none endmodel
node -1 0 none model -31 -0.07 -12 270 testowo/dom_1.t3d none endmodel
node -1 0 none model -32 -0.07 22 270 testowo/dom_4.t3d none endmodel
node -1 0 none model -30.5 -0.07 56 270 testowo/dom_3.t3d none endmodel
node -1 0 none model 29 -0.077 -90 90 testowo/dom_1.t3d none endmodel
node -1 0 none model 30 -0.161 -64 90 testowo/dom_3.t3d none endmodel
node -1 0 none model 29.5 -0.28 -34 90 testowo/dom_4.t3d none endmodel
node -1 0 none model 30 -0.408 2 90 testowo/dom_2.t3d none endmodel
node -1 0 none model 31 -0.213 34 90 testowo/dom_1.t3d none endmodel
node -1 0 none model 30 0.036 68 90 testowo/dom_2.t3d none endmodel
node -1 0 none model 29 0.136 104 90 testowo/dom_4.t3d none endmodel
node -1 0 none model 26 -0.026 -105 180 testowo/latarnia_ulica.t3d none lights 3 endmodel
node -1 0 none model -26 -0.12 -105 0 testowo/latarnia_ulica.t3d none lights 3 endmodel
node -1 0 none model 26 -0.207 -60 180 testowo/latarnia_ulica.t3d none lights 3 endmodel
node -1 0 none model -26 -0.12 -60 0 testowo/latarnia_ulica.t3d none lights 3 endmodel
node -1 0 none model 26 -0.341 -15 180 testowo/latarnia_ulica.t3d none lights 3 endmodel
node -1 0 none model -26 -0.12 -15 0 testowo/latarnia_ulica.t3d none lights 3 endmodel
node -1 0 none model 26 -0.227 30 180 testowo/latarnia_ulica.t3d none lights 3 endmodel
node -1 0 none model -26 -0.12 30 0 testowo/latarnia_ulica.t3d none lights 3 endmodel
node -1 0 none model 26 -0.018 75 180 testowo/latarnia_ulica.t3d none lights 3 endmodel
node -1 0 none model -26 -0.12 75 0 testowo/latarnia_ulica.t3d none lights 3 endmodel
node -1 0 none model 26 0.101 120 180 testowo/latarnia_ulica.t3d none lights 3 endmodel
node -1 0 none model -26 -0.12 120 0 testowo/latarnia_ulica.t3d none lights 3 endmodel
node -1 0 none model 18 -0.12 -140 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -135 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -130 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -125 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -120 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -115 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -110 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -105 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -100 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -95 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -90 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -85 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -80 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -75 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -70 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -65 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -60 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -55 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -50 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -45 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -40 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -35 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -30 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -25 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -20 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -15 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -10 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 -5 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 0 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 5 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 20 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 25 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 30 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 35 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 40 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 45 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 50 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 55 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 60 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 65 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 70 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 75 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 80 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 85 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 90 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 95 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 100 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 105 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 110 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 115 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 120 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 125 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 130 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 135 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 140 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 145 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 150 90 testowo/siatka.t3d none endmodel
node -1 0 none model 18 -0.12 155 90 testowo/siatka.t3d none endmodel
node -1 0 none model -17.6 -0.1 -24 270 testowo/auto_1.t3d none endmodel
node -1 0 none model -17.6 -0.1 -21 90 testowo/auto_2.t3d none endmodel
node -1 0 none model -17.6 -0.1 -15 90 testowo/auto_3.t3d none endmodel
node -1 0 none model 19.6 -0.1 14 0 testowo/auto_2.t3d none endmodel
node -1 0 none model -16 -0.12 330 270 testowo/podstacja.t3d none endmodel
