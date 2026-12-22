# Latexo icon

The bar heart: five load bars in the shape of a heart on a red tile. Two drawings of it, both
copied to `crates/latexo-app/assets/`, which the app paints:

- `latexo.svg`: the master, from 32 px up.
- `latexo-small.svg`: 24 px and less, with the bars further apart so they do not blur together.

The PNG sizes under `png/` and the Windows icon are generated from them and committed:

```
for s in 16 24; do rsvg-convert -w $s -h $s latexo-small.svg -o png/latexo-$s.png; done
for s in 32 48 64 128 256 512 1024; do
  rsvg-convert -w $s -h $s latexo.svg -o png/latexo-$s.png
done
magick png/latexo-{16,24,32,48,64,128,256}.png ../../crates/latexo-app/assets/latexo.ico
magick png/latexo-32.png -depth 8 RGBA:../../crates/latexo-app/assets/tray-32.rgba
```
