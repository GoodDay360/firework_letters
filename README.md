# Firework Letters

A Horizon WebAssembly mod. It adds a Letter Firework you can rename in an anvil. When the rocket bursts, its name is written in the sky in coloured sparks, for example `2027` or `HAPPY NEW YEAR`.

The mod runs on the server only. Players can join with a vanilla client.

## How to play

1. Craft Letter Fireworks. Both recipes are shapeless and fit the 2x2 grid in your inventory:
   - Vertical Letter Firework: 1 paper, 1 gunpowder, 1 coal or charcoal. Makes 3. The text stands up in the sky like a sign, turned to the nearest player.
   - Horizontal Letter Firework: 1 paper, 1 gunpowder, 1 stick. Makes 3. The text lies flat overhead and faces down, so it reads the right way round for the nearest player looking up at it. It lines up with the way that player is facing.

   Add more gunpowder for a bigger show, up to 3 in total. 1 gunpowder: normal letters. 2: letters half as big again. 3: letters twice as big, with a higher flight (flight duration 3). With 3 gunpowder the recipe has 5 items, so it needs a crafting table. The item's lore shows its size.

   You can also make a rocket you already have bigger: put one Letter Firework and 1 or 2 gunpowder in any crafting grid, and you get the same rocket 1 or 2 sizes up, with its name and kind kept. Size 3 is the largest.

   All 6 recipes are in every player's recipe book from the moment they join.
2. Rename the rockets in an anvil to what you want written, for example `2027`. Renaming costs 1 level, as it does for any item.
3. Launch one. It flies like a flight-duration-2 rocket (about 20 to 36 blocks up). When it bursts:
   - each character pops in with a spark burst and a note-block chime that climbs in pitch along the text;
   - the full text glows in coloured dust with end-rod sparkles, with a level-up chime and a twinkle;
   - after about 3 seconds the letters break into falling sparks with a crackle.

   The text faces the nearest player.

Notes:

- The font has letters, digits and `! ? . , : ' " - + = / & # < > ( ) * $ % _` and a heart. Lowercase is drawn as uppercase. Other characters leave a gap.
- Horizontal names longer than 12 characters wrap onto more lines at spaces.
- Particles are sent forced: players up to 512 blocks away see them, whatever their particle setting. Sounds carry about 80 blocks.
- A Letter Firework with no name bursts like a normal rocket.
- Everything is vanilla particles, sounds, recipes and advancements, so players join with a vanilla client.

## Build

Needs `cargo horizon-mod` built from the Horizon commit pinned in `Cargo.toml` (`[package.metadata.horizon] sdk`).

```sh
cargo horizon-mod build --wasm
```

The package is `target/horizon-mod/firework_letters.hmod`. Copy it into the server's `horizon-mods/` folder and add `mod.firework_letters:true` to `horizon-mods.txt`.

`build.bat` (Windows) and `build.sh` do the same and install it into a "Firework Letters Dev" instance of Easy Horizon.

Unit tests: `cargo test --lib`.

## GitHub build

`.github/workflows/build.yml` runs on every push to the `build` branch (and by hand from the Actions tab). It runs the tests, builds the `.hmod` against the server's game source (`GAME_COMMIT`), checks it the way the registry does, and uploads it to a draft release `v<version>`.
