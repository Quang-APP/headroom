# What Headroom is made of

Headroom itself is free software under the GNU General Public License, version 3 or later. The text is in `LICENSE`.
It does not contain code, names or artwork of FL Studio or any other commercial program.

## Sounds

The sound library is made by `tools/sounds/build.py` out of these free recordings. They were shortened, brought to one
level, tuned and looped for this app.

| What | From | Licence |
| --- | --- | --- |
| Grand piano | [Salamander Grand Piano V3](https://github.com/sfzinstruments/SalamanderGrandPiano), recorded by Alexander Holm | CC BY 3.0: its maker has to be named, as here |
| Upright pianos, harpsichord, organ, dan tranh, harp, strumstick, kalimba, mallets, saxophone, recorder, ocarina, harmonica, orchestral percussion, claps | [Versilian Community Sample Library](https://github.com/sgossner/VCSL) by Versilian Studios | CC0 |
| Violins, violas, cellos, basses, brass, flute, clarinet, oboe, bassoon | [VSCO 2 Community Edition](https://github.com/sgossner/VSCO-2-CE) by Versilian Studios | CC0 |
| Live drum kit | [Virtuosity Drums](https://github.com/sfzinstruments/virtuosity_drums) by Versilian Studios, Virtuosity Musical Instruments and Austin McMahon | CC0 |
| Single drums, loops, effects | [Samples of Sonic Pi](https://github.com/sonic-pi-net/sonic-pi/tree/dev/etc/samples), from freesound.org and Arovane | CC0 |
| Example songs, all built-in presets | made for Headroom | CC0 |

## Plugins that come along

| What | From | Licence |
| --- | --- | --- |
| Surge XT, Surge XT Effects and their patches | [Surge Synth Team](https://github.com/surge-synthesizer/surge) | GPL 3 or later. Built from the unchanged source |
| Airwindows, all of its effects | [Airwindows](https://github.com/airwindows/airwindows) by Chris Johnson, packed for other programs by [Paul Walker](https://github.com/baconpaul/airwin2rack) | MIT. The thin wrapper around it is in `tools/airwindows` |

They run as programs of their own beside the app. Plugins you install yourself keep their own terms.

## Looks

| What | From | Licence |
| --- | --- | --- |
| Letters | [Bricolage Grotesque](https://github.com/ateliertriay/bricolage) by Mathieu Triay | SIL Open Font License 1.1 (`assets/fonts/OFL-Bricolage.txt`) |
| Icons | [Lucide](https://github.com/lucide-icons/lucide) | ISC |

## MP3

MP3 files are written with [LAME](https://lame.sourceforge.io), LGPL, through the `mp3lame-encoder` library.
