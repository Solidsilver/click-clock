# Credits

Click Clock's own code, icons, and sounds, which it makes while it runs, are under the [GPL, version 3 or later](LICENSE). Everything else keeps its own terms.

| What | Where | Source and terms |
| --- | --- | --- |
| Digits | `pkg/fonts` | [Archivo](https://github.com/Omnibus-Type/Archivo) by the Archivo Project Authors, [SIL Open Font License 1.1](pkg/fonts/ClickClockDigits-OFL.txt). Changed by [digits.py](tools/digits.py): only the digits, wide and all of the same width, under another name |
| AI use badge | `docs/ai-use` | [0rwx](https://0rwx.com/) |
| Rust crates | in the programs | Their licenses are in [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt), written by [licenses.py](tools/licenses.py). Symphonia, which decodes sound files, is under the [MPL 2.0](https://www.mozilla.org/MPL/2.0/) |
| gtk4-layer-shell | copied to the phone by `build.sh` and `install.sh` | [MIT](https://github.com/wmww/gtk4-layer-shell/blob/main/LICENSE) |

GTK, libadwaita, Pango, and PulseAudio's library come from the system.
