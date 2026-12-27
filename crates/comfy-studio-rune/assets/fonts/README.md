# Studio type and artwork

The desktop app embeds Inter Variable for text and Newsreader Variable for
display type. Both are distributed under the SIL Open Font License 1.1.
Use Copy font licenses in Studio preferences to copy both notices.

| Font | Source | Notice |
| --- | --- | --- |
| Inter | [The Inter Project Authors](https://github.com/rsms/inter) | [Inter-OFL.txt](Inter-OFL.txt) |
| Newsreader | [Production Type](https://github.com/productiontype/Newsreader) | [OFL-Newsreader.txt](OFL-Newsreader.txt) |
| Outfit 1.100 | [The Outfit Project Authors](https://github.com/Outfitio/Outfit-Fonts) | [Outfit-OFL.txt](Outfit-OFL.txt) |
| Fugaz One 1.002 | [LatinoType Limitada, Google Fonts](https://github.com/google/fonts/tree/main/ofl/fugazone) | [FugazOne-OFL.txt](FugazOne-OFL.txt) |

The iPhone app bundles the Outfit and Fugaz One notices and Fugaz One file in `ios/Resources`.
Its two static Outfit instances give SwiftUI and the UIKit prompt editor
stable PostScript names. To reproduce them with FontTools from this folder:

```sh
fonttools varLib.instancer Outfit-Variable.ttf wght=400 --update-name-table --output ../../../../ios/Resources/Outfit-Regular.ttf
fonttools varLib.instancer Outfit-Variable.ttf wght=600 --update-name-table --output ../../../../ios/Resources/Outfit-SemiBold.ttf
```

The Studio heart and glint are original artwork under the repository's MIT
license. Run `cargo run --bin comfy-studio -- --export-brand target/brand`
from the repository root. Copy `AppIcon-1024.png` into the iOS `AppIcon.appiconset`
and the other generated files into the desktop `assets/icons` directory.
The iPhone icon is opaque. Windows and macOS use rounded tiles.
