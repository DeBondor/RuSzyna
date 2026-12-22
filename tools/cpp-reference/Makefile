# SPDX-License-Identifier: MPL-2.0
# Run by build.sh, which sets HERE, CPP, GLM and OUT.

# the flags which decide the results: the arithmetic of doubles in SSE2, nothing fused, nothing reordered (see README.md)
FPFLAGS := -O2 -msse2 -mfpmath=sse -ffp-contract=off -fno-fast-math
CXXFLAGS := -std=c++20 -g0 -w -pipe $(FPFLAGS)
INCLUDES := -I$(HERE)/shim -I$(CPP) -I$(CPP)/global_include -I$(CPP)/ref/glad/include -I$(GLM)

# the sources of MaSzyna, compiled unmodified
PHYSICS := $(wildcard $(CPP)/physics/*.cpp $(CPP)/physics/components/*.cpp $(CPP)/physics/components/*/*.cpp \
	$(CPP)/physics/steam/*.cpp $(CPP)/physics/etcs/*.cpp)
SUPPORT := $(addprefix $(CPP)/,utilities/parser.cpp utilities/parsertape.cpp utilities/utilities.cpp \
	utilities/crashdump_format.cpp simulation/simulationsnapshot.cpp scripting/ladderlogic.cpp \
	vehicle/derailmotion.cpp vehicle/fieldshunting.cpp vehicle/odometer.cpp world/worldgeometry.cpp scene/sn_utils.cpp)
OURS := $(wildcard $(HERE)/src/*.cpp)

OBJECTS := $(patsubst $(CPP)/%.cpp,$(OUT)/obj/cpp/%.o,$(PHYSICS) $(SUPPORT)) \
	$(patsubst $(HERE)/src/%.cpp,$(OUT)/obj/ours/%.o,$(OURS))

$(OUT)/bin/cpp-reference.exe: $(OBJECTS)
	@echo link
	@g++ -static -s -o $@ $^

# waits while less than 3 GB of memory is free: others build on the same machine
$(OUT)/obj/cpp/%.o: $(CPP)/%.cpp $(HERE)/Makefile $(HERE)/shim/stdafx.h
	@mkdir -p $(@D)
	@sh $(HERE)/wait-for-memory.sh
	@echo $*
	@g++ $(CXXFLAGS) $(INCLUDES) -MMD -MP -c -o $@ $<

$(OUT)/obj/ours/%.o: $(HERE)/src/%.cpp $(HERE)/Makefile $(HERE)/shim/stdafx.h
	@mkdir -p $(@D)
	@sh $(HERE)/wait-for-memory.sh
	@echo ours/$*
	@g++ $(CXXFLAGS) -fno-access-control $(INCLUDES) -MMD -MP -c -o $@ $<

-include $(OBJECTS:.o=.d)
