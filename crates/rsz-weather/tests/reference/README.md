# The weather of the original, compiled

`build.sh` compiles the weather of MaSzyna as it is in `$RSZ_CPP_DIR` (weather, climate and its table, snow cover, rail
surface, sun, moon, sky dome, live weather report; the wind, the light and the conversion of the map are cut out of
`simulationenvironment.cpp` and `editorGeoMap.cpp`) with `main.cpp` around it and small headers in `shim` instead of the rest
of the game, and runs it. The results go to `$RSZ_WEATHER_REFERENCE`, by default `D:/ruszyna-target/rsz-weather/reference`:

- `year0.bin` ... `year5.bin`: every hour of a year in six climates, all of the state;
- `climate.bin`: every kind of weather of every month of every station, with three seeds;
- `map.bin`: the places of a net of points over Poland;
- `answers.txt`, `reports.txt`: made-up answers of Open-Meteo and what they are read as.

The generator of random numbers of the original is exchanged for ours (`shim/utilities/utilities.h`), so that both draw
the same days and gusts. Then:

    RSZ_WEATHER_REFERENCE=D:/ruszyna-target/rsz-weather/reference \
        cargo test -p rsz-weather --test reference -- --ignored --nocapture
