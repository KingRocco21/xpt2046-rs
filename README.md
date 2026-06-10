# xpt2046-rs
<img src="images/XPT2046_chip.jpg" alt="The XPT2046 chip." width="256">
    
This is a Rust crate for working with the XPT2046, which is a 4-wire resistive touch screen controller.

This crate is no-std and no-alloc.

It makes use of [embedded-hal](https://crates.io/crates/embedded-hal) and [embedded-hal-async](https://crates.io/crates/embedded-hal-async),
and requires you to bring your own [SpiDevice](https://docs.rs/embedded-hal/1.0.0/embedded_hal/spi/trait.SpiDevice.html).

## Features
 - [EasyDMA](https://docs.embassy.dev/embassy-nrf/git/nrf51/index.html#easydma-considerations) compatible if you enable the `nrf` cargo feature
   - Compatibility proven in [godbolt](https://rust.godbolt.org/z/635nf8GhE)
 - Getting the location of a touch
 - Getting the resistance of a touch (also known as Z resistance), which is inversely proportional to the pressure on the screen.
 - Using a display to perform calibration, which allows you to get points in the coordinate system of the display.
    - If you rotate or flip the display, you can recalibrate to get points in the new coordinate system.
 - Asynchronously awaiting multiple kinds of presses.
 - Making custom data requests to the XPT.
   This allows you to get other data from the XPT such as auxiliary input, battery voltage and chip temperature,
   but you'll have to use the [datasheet](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf) to parse the output yourself.

## Warnings
### Spurious Interrupts
SPI clock rates such as 2 MHz and greater are known to occasionally cause a falling edge in `PEN_IRQ` upon releasing the touchscreen.
You can reduce the rate of these errors by lowering the clock rate, or filter them out with a y-coordinate filter or a debounce time.

Author's note: Personally, I use 2 MHz and calibrate until the false y-values I get are different enough from real y-values to filter out.

## Credits
Thanks to [VersBinarii](https://github.com/VersBinarii) for creating the [first XPT2046 driver in Rust](https://github.com/VersBinarii/xpt2046).

Thanks to Wendy Fang and Tony Chang from Texas Instruments for explaining [how to calibrate touch screens](https://www.ti.com/lit/an/slyt277/slyt277.pdf) and [how to reduce analog input noise](https://www.ti.com/lit/an/sbaa155a/sbaa155a.pdf).

## License
This crate is licensed under either of
- MIT license ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option.

## Contribution
Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.

## [REAL Rating](https://www.realgoodai.org/real-rating)
<img src="images/REAL Rating 0.png" alt="REAL Level 0: No AI" width="128">

This crate was made with the help of completions in an IDE with AI features disabled.
The use of AI in this crate's dependencies has not been checked.
