// Testowo: a distant signal: name, x, y, z, angle
// CC0. Written by content/generator, change that instead.
node -1 0 (p1) model (p2) (p3) (p4) (p5) testowo/tarcza.t3d none lights 0 1 endmodel
node -1 0 (p1)_sem memcell (p2) (p3) (p4) SetVelocity -1 0 none endmemcell
event (p1)_info getvalues 0 (p1)_sem endevent

// the signal is at stop
event (p1)_od1_l lights 0 (p1) 0 1 endevent
event (p1)_od1_v updatevalues 0 (p1)_sem SetVelocity -1 0 endevent
event (p1)_od1 multiple 0 none (p1)_od1_l (p1)_od1_v endevent

// the signal is clear
event (p1)_od2_l lights 0 (p1) 1 0 endevent
event (p1)_od2_v updatevalues 0 (p1)_sem SetVelocity -1 -1 endevent
event (p1)_od2 multiple 0 none (p1)_od2_l (p1)_od2_v endevent

// 40 km/h at the signal
event (p1)_od4_l lights 0 (p1) 0 2 endevent
event (p1)_od4_v updatevalues 0 (p1)_sem SetVelocity -1 40 endevent
event (p1)_od4 multiple 0 none (p1)_od4_l (p1)_od4_v endevent
