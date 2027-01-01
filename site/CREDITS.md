# What this site is made with

Everything that is drawn here, in three dimensions and in dots, was made for it, the chess pieces too, and so were its sounds. No picture, model, sound or component was taken from anywhere. `public/computer.webp` and `public/computer-small.webp` are pictures of the scene itself, made by [`poster.mjs`](poster.mjs).

## Programs in the page

| What | Licence |
|---|---|
| [React](https://react.dev) 18 | MIT |
| [three.js](https://threejs.org) | MIT |

## Faces

| Face | By | Licence | For |
|---|---|---|---|
| [Bitcount Prop Single](https://fonts.google.com/specimen/Bitcount+Prop+Single) | Petr van Blokland | OFL 1.1 | Large words, as lamps |
| [Jersey 25](https://fonts.google.com/specimen/Jersey+25) | Sarah Cadigan-Fried | OFL 1.1 | Names, figures, buttons |
| [Hanken Grotesk](https://fonts.google.com/specimen/Hanken+Grotesk) | Alfredo Marco Pradil | OFL 1.1 | Text |
| [Sometype Mono](https://fonts.google.com/specimen/Sometype+Mono) | Ryoichi Tsunekawa | OFL 1.1 | What machines said |

They come from [Fontsource](https://fontsource.org). The text of the licence is in [`public/fonts-license.txt`](public/fonts-license.txt).

## Used while it is built

[Vite](https://vite.dev), [Vitest](https://vitest.dev), [Shiki](https://shiki.style), [marked](https://marked.js.org) (MIT), [TypeScript](https://www.typescriptlang.org), [sharp](https://sharp.pixelplumbing.com), [Playwright](https://playwright.dev) (Apache 2.0).

## Known ways of doing things

Ordered dithering is by B. E. Bayer (1973). The tone curve is the neutral one of the [Khronos Group](https://github.com/KhronosGroup/ToneMapping), written out again. `public/rules.wasm` is this repository's own code, built from [`rules/`](rules).
Edges are made soft by the way of T. Lottes (FXAA, 2009), written out again for what is seen here.
