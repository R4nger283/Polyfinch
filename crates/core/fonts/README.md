# The letters of 3D texts

`letters.ttf` is compiled into the core (`src/text.rs`). It is Inter, bold, cut down to what a text
needs: about 600 letters (Latin with all Turkish ones, Greek, Cyrillic, currency signs), their
widths, and how near two of them stand to each other. Everything else is gone: other weights,
shaping rules, hints.

- Copyright The Inter Project Authors (https://github.com/rsms/inter), SIL Open Font License 1.1:
  `OFL.txt`. The program shows the licence under Help → About.
- Made out of the npm package `@fontsource-variable/inter`, which the window uses as well. Another font changes how texts look that people write from then on; a saved
  text keeps its geometry until its words are changed.
