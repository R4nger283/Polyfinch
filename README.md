![Polyfinch](images/cover.png)

I'm making a Windows program for people who have never done any 3D modelling. If you once opened Blender, saw all those buttons and closed it again, give this a try.

It comes with a few short lessons. You start by finding your way around, then you build a table and a cup. Not into lessons? Skip them and just poke around.

There are a few finished models in it too, like this rocket. Open one and take it apart if you want to see how it's made. You can also [turn the rocket around on the website](https://r4nger283.github.io/Polyfinch/).

![The rocket example turning around once](images/rocket.webp)

### [Download for Windows](../../releases/latest/download/Polyfinch-setup.exe)

Windows will probably warn you about an "unknown publisher". Getting rid of that takes a paid certificate and I don't have one yet. Click "More info", then "Run anyway". You need 64-bit Windows, and so far it has only been tried on Windows 11.

I'm working on Linux and Mac versions too. Linux comes first, then Mac. There's nothing to download for them yet.

You only have to download it once. When there's a new version the program fetches it by itself and installs it after you close it. You can turn that off in the settings. Apart from that it never goes online, and there's no account to create.

It opens and saves glTF, OBJ and STL, so you can take your model to a game engine or a 3D printing program.

![The cup lesson: the step on the left, a cylinder in the middle](images/lesson.webp)

It's still an early version and something will break. When it does, [tell me here](../../issues). If you also attach the file you get from Help > Save Problem Report, I'll find the problem a lot faster.

### What's new

- 0.1.3: If you have animations turned off in Windows, the box you drag to select things used to stand still until you stopped moving the mouse. Now it follows the mouse.
- 0.1.2: The first click on an object used to freeze the program for a moment. That's gone.

[All versions](../../releases)

### What I'm working on

The next bigger version is 0.2. These things already work on my computer:

- Effects you can change later, like mirror, repeat, smooth, bend and twist
- Cutting holes and joining shapes
- Drawing your own shape and giving it a thickness, or spinning it into a vase
- Saving what you made as a shape of your own, so you can add it again with one click
- Stars, gears that fit into each other, and screws with their nuts
- 3D text
- Turning an SVG drawing, like a logo, into a 3D shape
- A check that shows what would go wrong if you 3D printed your model, and fixes most of it with one click
- Starting a model for your 3D printer, with the printer's bed drawn on the ground
- Saving 3MF for 3D printing, and PLY
- Scenes with hundreds of objects run a lot smoother

I still want to add three more lessons. Linux comes after that, then colours and materials.

### What you need

I haven't tried it on a slow computer yet, so these are guesses.

- At least 64-bit Windows 10, a 2-core processor, 4 GB of memory and a graphics card that can do DirectX 11
- Better with Windows 11, 4 cores and 8 GB of memory

The program uses Microsoft's WebView2, which most Windows computers already have. If yours doesn't, the setup downloads it, so you need to be online that one time.

### Supported languages

- English
- Turkish

You can switch between them with the TR / EN button at the top of the program. The lessons are in both languages too.

### Building it yourself

The source code is here too, under the MIT licence. You need [Node 24](https://nodejs.org), [Rust](https://rustup.rs) and the C++ build tools that come with Visual Studio.

```
cargo install wasm-pack
npm install
npm run tauri dev
```

The first start takes a few minutes because it builds everything. The tests are `cargo test` and `npm test`.
