![Polyfinch](images/cover.png)

I'm making a program for people who have never done any 3D modelling. If you once opened Blender, saw all those buttons and closed it again, give this a try.

It comes with a few short lessons. You start by finding your way around, then you build a table, a cup and a toy plane. In the last one you make a name tag for a 3D printer. Not into lessons? Skip them and just poke around.

There are a few finished models in it too, like this rocket. Open one and take it apart if you want to see how it's made. You can also [turn the rocket around on the website](https://r4nger283.github.io/Polyfinch/).

![The rocket example turning around once](images/rocket.webp)

### [Download for Windows](../../releases/latest/download/Polyfinch-setup.exe)

Windows will probably warn you about an "unknown publisher". Getting rid of that takes a paid certificate and I don't have one yet. Click "More info", then "Run anyway". You need 64-bit Windows 10 or 11.

You only have to download it once. When there's a new version the program fetches it by itself and installs it after you close it.

### [Download for Linux (.deb)](../../releases/latest/download/Polyfinch-amd64.deb)

The Linux version is new, so treat it as a trial. It's for Ubuntu 22.04 or newer and Debian 12 or newer. I installed it on clean copies of both and it worked. If the window stays empty for a few seconds when you open it, just wait.

When there's a newer version, the program tells you and you install it from Help > About. It asks for your password then, because on Linux the program belongs to the system.

A Mac version comes later. There's nothing to download for it yet.

### What else to know

The program looks for new versions on its own, and you can turn that off in the settings. Apart from that it never goes online, and there's no account to create.

It opens and saves glTF, OBJ, STL and PLY, so you can take your model to a game engine or another 3D program. It can open SVG drawings too, and it saves 3MF for 3D printing. The 3MF and STL files I tried open fine in PrusaSlicer, but I haven't printed anything on a real printer yet.

![The cup lesson: the step on the left, a cylinder in the middle](images/lesson.webp)

It's still an early version and something will break. When it does, [tell me here](../../issues). If you also attach the file you get from Help > Save Problem Report, I'll find the problem a lot faster.

### What's new

0.3.0 is the first version for Linux. Your models are the same files on both, so you can start one on Windows and carry on with it on Linux. On Windows almost nothing has changed.

0.2.1 fixed a few things that went wrong in 0.2.0:

- If you made a shape smooth three times in a row on a computer with little memory, the program could close. It needs less than half the memory for that now. If that's still too much, it leaves the last effect out and tells you why.
- The window used to freeze for a second or two while a heavy effect was worked out. It keeps moving now.
- When the graphics card ran out of memory, the 3D view just stayed empty. Now the program tells you what happened and what you can do.
- Renaming one of your own shapes could make it show up twice.

[All versions](../../releases)

### What I'm working on

Colours and materials come next. Everything has the same colour right now. The Mac version comes later.

### What you need

I also test it on a slow cloud computer with Linux. It has half a processor core, 1 GB of memory and no graphics card. Small models work there, big ones get slow. For normal use:

- At least 64-bit Windows 10, a 2-core processor, 4 GB of memory and a graphics card that can do DirectX 11
- Better with Windows 11, 4 cores and 8 GB of memory
- On Linux a 64-bit Ubuntu 22.04 or Debian 12, or something newer

On Windows the program uses Microsoft's WebView2, which most computers already have. If yours doesn't, the setup downloads it, so you need to be online that one time.

### Supported languages

- English
- Turkish

You can switch between them with the TR / EN button at the top of the program. The lessons are in both languages too.

### Building it yourself

The source code is here too, under the MIT licence. You need [Node 24](https://nodejs.org), [Rust](https://rustup.rs) and the C++ build tools that come with Visual Studio. On Linux you need [these packages](https://v2.tauri.app/start/prerequisites/#linux) instead of Visual Studio.

```
cargo install wasm-pack
npm install
npm run tauri dev
```

The first start takes a few minutes because it builds everything. The tests are `cargo test` and `npm test`.
