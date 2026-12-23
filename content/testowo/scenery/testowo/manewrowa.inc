// Testowo: a shunting signal: name, x, y, z, angle
// CC0. Written by content/generator, change that instead.
node -1 0 (p1) model (p2) (p3) (p4) (p5) testowo/manewrowa.t3d none lights 1 0 endmodel
node -1 0 (p1)_sem memcell (p2) (p3) (p4) ShuntVelocity 0 0 none endmemcell
event (p1)_info getvalues 0 (p1)_sem endevent

// no shunting
event (p1)_ms1_l lights 0 (p1) 1 0 endevent
event (p1)_ms1_v updatevalues 0 (p1)_sem ShuntVelocity 0 0 endevent
event (p1)_ms1 multiple 0 none (p1)_ms1_l (p1)_ms1_v endevent

// shunting allowed
event (p1)_ms2_l lights 0 (p1) 0 1 endevent
event (p1)_ms2_v updatevalues 0 (p1)_sem ShuntVelocity 40 0 endevent
event (p1)_ms2 multiple 0 none (p1)_ms2_l (p1)_ms2_v endevent
