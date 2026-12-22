// SPDX-License-Identifier: MPL-2.0
// Read by generate.py through the debugger: every structure of the physics, in one object.

#include "stdafx.h"
#include "physics/vehicle.h"
#include "physics/brakes.h"
#include "physics/oerlikonest.h"
#include "physics/components/st43/maincircuit.h"
#include "physics/components/st44/maincircuit.h"
#include "physics/components/sp32/maincircuit.h"
#include "physics/components/sm41/maincircuit.h"
#include "physics/consistbraking.h"
#include "physics/steam/locomotive.h"
physics::Vehicle *probe; int size=sizeof(physics::Vehicle);
#define K(n,T) T *p##n; int s##n=sizeof(T);
K(1,TWest)K(2,TESt3AL2)K(3,TESt4R)K(4,TEStED)K(5,TEStEP1)K(6,TCV1L_TR)K(7,TKE)K(8,TNESt3)K(9,TESt3)
K(10,TFV4a)K(11,TFV4aM)K(12,TMHZ_EN57)K(13,TMHZ_K5P)K(14,TMHZ_6P)K(15,TM394)K(16,TSt113)K(17,KnorrD2)K(18,Ttest)K(19,TFD1)K(20,TH1405)K(21,TFVel6)K(22,TFVE408)
K(23,TPrzeciwposlizg)K(24,TRapid)K(25,TPrzekCiagly)K(26,TPrzek_PZZ)K(27,TPrzekZalamany)K(28,TPrzekED)K(29,TBrakeCyl)
K(30,physics::st43::MainCircuit)K(31,physics::st44::MainCircuit)K(32,physics::sp32::MainCircuit)K(33,physics::sm41::MainCircuit)K(34,physics::ConsistBrakeBlending)
K(35,steam::detailed::locomotive)K(36,steam::detailed::locomotive_output)
int main(){return size;}
