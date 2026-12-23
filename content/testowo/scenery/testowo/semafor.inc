// Testowo: a main signal: name, x, y, z, angle
// CC0. Written by content/generator, change that instead.
node -1 0 (p1) model (p2) (p3) (p4) (p5) testowo/semafor.t3d none lights 0 0 1 0 0 endmodel
node -1 0 (p1)_sem memcell (p2) (p3) (p4) SetVelocity 0 0 none endmemcell
event (p1)_info getvalues 0 (p1)_sem endevent

// stop
event (p1)_s1_l lights 0 (p1) 0 0 1 0 0 endevent
event (p1)_s1_v updatevalues 0 (p1)_sem SetVelocity 0 0 endevent
event (p1)_s1 multiple 0 none (p1)_s1_l (p1)_s1_v endevent

// clear
event (p1)_s2_l lights 0 (p1) 1 0 0 0 0 endevent
event (p1)_s2_v updatevalues 0 (p1)_sem SetVelocity -1 -1 endevent
event (p1)_s2 multiple 0 none (p1)_s2_l (p1)_s2_v endevent

// clear, the next one is at stop
event (p1)_s5_l lights 0 (p1) 0 1 0 0 0 endevent
event (p1)_s5_v updatevalues 0 (p1)_sem SetVelocity -1 0 endevent
event (p1)_s5 multiple 0 none (p1)_s5_l (p1)_s5_v endevent

// 40 km/h, then clear
event (p1)_s10_l lights 0 (p1) 1 0 0 1 0 endevent
event (p1)_s10_v updatevalues 0 (p1)_sem SetVelocity 40 -1 endevent
event (p1)_s10 multiple 0 none (p1)_s10_l (p1)_s10_v endevent

// 40 km/h, the next one is at stop
event (p1)_s13_l lights 0 (p1) 0 1 0 1 0 endevent
event (p1)_s13_v updatevalues 0 (p1)_sem SetVelocity 40 0 endevent
event (p1)_s13 multiple 0 none (p1)_s13_l (p1)_s13_v endevent

// shunting allowed
event (p1)_ms2_l lights 0 (p1) 0 0 0 0 1 endevent
event (p1)_ms2_v updatevalues 0 (p1)_sem ShuntVelocity 40 0 endevent
event (p1)_ms2 multiple 0 none (p1)_ms2_l (p1)_ms2_v endevent
