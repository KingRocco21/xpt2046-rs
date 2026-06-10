//! `xpt2046-rs` contains a driver for the XPT2046, which is a 4-wire resistive touch screen controller.
//!
//! This crate is no-std and no-alloc.
//!
//! It makes use of [`embedded_hal`] and [`embedded_hal_async`],
//! and requires you to bring your own [`SpiDevice`].
//!
//! # Features
//! - [EasyDMA](https://docs.embassy.dev/embassy-nrf/git/nrf51/index.html#easydma-considerations) compatible if you enable the `nrf` cargo feature
//!   - Compatibility proven in [godbolt](https://rust.godbolt.org/z/635nf8GhE)
//! - Getting the location of a touch
//! - Getting the resistance of a touch (also known as Z resistance), which is inversely proportional to the pressure on the screen.
//! - Using a [display](`DrawTarget`) to perform calibration, which allows you to get [`Point`]s in the coordinate system of the display.
//!   - If you rotate or flip the display, you can recalibrate to get points in the new coordinate system.
//! - Asynchronously awaiting multiple kinds of presses.
//! - Making custom data requests to the XPT.
//!   This allows you to get other data from the XPT such as auxiliary input, battery voltage and chip temperature,
//!   but you'll have to use the [datasheet](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf) to parse the output yourself.
//!
//! # Warnings
//! ## Spurious Interrupts
//! SPI clock rates such as 2 MHz and greater are known to occasionally cause a falling edge in `PEN_IRQ` upon releasing the touchscreen.
//! You can reduce the rate of these errors by lowering the clock rate, or filter them out with a y-coordinate filter or a debounce time.
//!
//! Author's note: Personally, I use 2 MHz and calibrate until the false y-values I get are different enough from real y-values to filter out.
//!
//! # How to Use
//! The driver has a [`Builder`](builder::Builder) that allows you to configure the driver before using it.
//! For example, you can choose not to provide a GPIO pin if you'd like to detect screen contact yourself.
//!
//! Head to the [`Builder`](builder::Builder) to get started.

#![no_std]

pub mod builder;
pub mod calibration;
pub mod touch;

use embedded_hal_async::digital::Wait;

use embedded_graphics::{
    Drawable,
    geometry::Point,
    pixelcolor::Rgb565,
    prelude::{DrawTarget, OriginDimensions, Primitive, RgbColor, Size},
    primitives::{PrimitiveStyle, Rectangle},
};
use embedded_hal::{
    digital::{ErrorType, InputPin},
    spi::{Operation, SpiDevice},
};
use glam::{Mat3, Vec2, Vec3};

use crate::{
    builder::{BUFFER_SIZE, Calibration, HasCoefficients, HasPin, Interrupt},
    calibration::Coefficients,
    touch::{Target, TargetF32, Touch, TouchF32},
};

/// The time (in nanoseconds) we must wait before the first rising edge of the clock [(Table 9, Page 27)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf).
const T_CSS: u32 = 100;

/// A default minimum Z resistance (Ohms) which is deemed a valid press.
///
/// The Z resistance of a press can be found in any mode.
pub const DEFAULT_MIN_Z_RESISTANCE: f32 = 800.;

/// The control byte we send when we want the X position.
///
/// Reasoning:
/// - S bit: Always high.
/// - A2-A0: 101 (Table 5)
/// - Mode: Low because we want 12 bit resolution instead of 8 bit. [(Page 21)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf)
/// - SER/DFR: Low because we want differential mode, which is "preferred" for X/Y/Z measurements. [(Page 22)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf)
/// - PD1-PD0: 01. This is necessary if we want the maximum measurement accuracy [(See Option 2 on Page 17)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf).
pub const GET_X_POSITION: u8 = 0b1101_0001;

/// The control byte we send when we want the Y position.
///
/// Reasoning:
/// - S bit: Always high.
/// - A2-A0: 001 (Table 5)
/// - Mode: Low because we want 12 bit resolution instead of 8 bit. [(Page 21)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf)
/// - SER/DFR: Low because we want differential mode, which is "preferred" for X/Y/Z measurements. [(Page 22)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf)
/// - PD1-PD0: 01. This is necessary if we want the maximum measurement accuracy [(See Option 2 on Page 17)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf).
pub const GET_Y_POSITION: u8 = 0b1001_0001;

/// The control byte we send when we want the Y position.
///
/// Reasoning:
/// - S bit: Always high.
/// - A2-A0: 001 (Table 5)
/// - Mode: Low because we want 12 bit resolution instead of 8 bit. [(Page 21)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf)
/// - SER/DFR: Low because we want differential mode, which is "preferred" for X/Y/Z measurements. [(Page 22)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf)
/// - PD1-PD0: 00. This is necessary if we want both the ADC on for taking measurements, and `PEN_IRQ` interrupts enabled. [(Table 8)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf)
pub const GET_Y_POSITION_AND_POWER_DOWN: u8 = 0b1001_0000;

/// The control byte we send when we want Z1.
///
/// Reasoning:
/// - S bit: Always high.
/// - A2-A0: 011 (Table 5)
/// - Mode: Low because we want 12 bit resolution instead of 8 bit. [(Page 21)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf)
/// - SER/DFR: Low because we want differential mode, which is "preferred" for X/Y/Z measurements. [(Page 22)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf)
/// - PD1-PD0: 01. This is necessary if we want the maximum measurement accuracy [(See Option 2 on Page 17)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf).
pub const GET_Z1_POSITION: u8 = 0b1011_0001;

/// The control byte we send when we want Z2.
///
/// Reasoning:
/// - S bit: Always high.
/// - A2-A0: 100 (Table 5)
/// - Mode: Low because we want 12 bit resolution instead of 8 bit. [(Page 21)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf)
/// - SER/DFR: Low because we want differential mode, which is "preferred" for X/Y/Z measurements. [(Page 22)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf)
/// - PD1-PD0: 00. This is necessary if we want both the ADC on for taking measurements, and `PEN_IRQ` interrupts enabled. [(Table 8)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf)
pub const GET_Z2_POSITION_AND_POWER_DOWN: u8 = 0b1100_0000;

/// Since we can't easily split reads into multiple commands, we need to perform simultaneous reads and writes.
const X_Y_COMMAND: [u8; 5] = [GET_X_POSITION, 0, GET_Y_POSITION_AND_POWER_DOWN, 0, 0];

const X_Y_Z1_Z2_COMMAND: [u8; BUFFER_SIZE] = [
    GET_X_POSITION,
    0,
    GET_Y_POSITION,
    0,
    GET_Z1_POSITION,
    0,
    GET_Z2_POSITION_AND_POWER_DOWN,
    0,
    0,
];

/// The driver for the XPT2046.
///
/// Some methods are async.
/// Don't forget you can use [`block_on`](https://docs.embassy.dev/embassy-futures/git/default/fn.block_on.html)
/// if you aren't using an async runtime.
#[derive(Debug)]
pub struct Xpt2046<'a, S, M> {
    /// The SPI device.
    spi: S,
    /// The buffer for receiving words.
    buffer: &'a mut [u8; BUFFER_SIZE],
    /// The driver mode.
    mode: M,
    /// The X plate resistance.
    x_plate_resistance: f32,
}

impl<'a, S, M> Xpt2046<'a, S, M>
where
    S: SpiDevice,
{
    /// Creates a new touchscreen device.
    const fn new(
        spi: S,
        buffer: &'a mut [u8; BUFFER_SIZE],
        mode: M,
        x_plate_resistance: f32,
    ) -> Self {
        Self {
            spi,
            buffer,
            mode,
            x_plate_resistance,
        }
    }

    /// Sends the given command.
    ///
    /// The command format can be found on [the datasheet](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf),
    /// or you can use one of the provided constants.
    ///
    /// # Errors
    /// Returns an error if the SPI transaction fails.
    pub fn write_custom(&mut self, command: u8) -> Result<(), S::Error> {
        // Pad the command to allow the conversion to finish.
        let command = [command, 0, 0];
        self.spi
            .transaction(&mut [Operation::DelayNs(T_CSS), Operation::Write(&command)])
    }

    /// Sends the given command and returns the 8 or 12-bit response in a [`u16`].
    ///
    /// The command format can be found on [the datasheet](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf),
    /// or you can use one of the provided constants.
    ///
    /// # Errors
    /// Returns an error if the SPI transaction fails.
    pub fn read_custom(&mut self, command: u8) -> Result<u16, S::Error> {
        let command = [command, 0, 0];
        self.spi.transaction(&mut [
            Operation::DelayNs(T_CSS),
            Operation::Transfer(&mut self.buffer[0..3], &command),
        ])?;

        let result = u16::from(self.buffer[1]) << 5 | u16::from(self.buffer[2] >> 3);

        Ok(result)
    }

    /// Returns a raw point regardless of whether the touchscreen is being touched.
    ///
    /// The point is in touch screen coordinates.
    ///
    /// # Errors
    /// Returns an error if the SPI transaction fails.
    pub fn point_raw(&mut self) -> Result<Touch, S::Error> {
        // I'm ignoring the propagation delay "tDO". Hopefully that's ok.
        self.spi.transaction(&mut [
            Operation::DelayNs(T_CSS),
            Operation::Transfer(
                &mut self.buffer[0..5],
                &cfg_select! {
                    feature = "nrf" => { X_Y_COMMAND.clone() }
                        _ => { X_Y_COMMAND }
                },
            ),
        ])?;

        let x = u16::from(self.buffer[1]) << 5 | u16::from(self.buffer[2]) >> 3;
        let y = u16::from(self.buffer[3]) << 5 | u16::from(self.buffer[4]) >> 3;

        Ok(Touch::new(x, y))
    }

    /// Returns Z1 and Z2 regardless of whether the touchscreen is being touched.
    ///
    /// Note that Z1 and Z2 are only part of what is needed to calculate Z resistance.
    ///
    /// # Errors
    /// Returns an error if the SPI transaction fails.
    pub fn z1_z2(&mut self) -> Result<(u16, u16), S::Error> {
        const Z1_Z2_COMMAND: [u8; 5] = [GET_Z1_POSITION, 0, GET_Z2_POSITION_AND_POWER_DOWN, 0, 0];
        // I'm ignoring the propagation delay "tDO". Hopefully that's ok.
        self.spi.transaction(&mut [
            Operation::DelayNs(T_CSS),
            Operation::Transfer(
                &mut self.buffer[0..5],
                &cfg_select! {
                    feature = "nrf" => { Z1_Z2_COMMAND.clone() }
                        _ => { Z1_Z2_COMMAND }
                },
            ),
        ])?;

        let z1 = u16::from(self.buffer[1]) << 5 | u16::from(self.buffer[2]) >> 3;
        let z2 = u16::from(self.buffer[3]) << 5 | u16::from(self.buffer[4]) >> 3;
        Ok((z1, z2))
    }

    /// Returns the Z resistance (Ohms) on the touchscreen regardless of whether it is being touched.
    ///
    /// The Z resistance is inversely proportional to the pressure on the touch panel.
    ///
    /// # Errors
    /// Returns an error if the SPI transaction fails.
    pub fn resistance(&mut self) -> Result<f32, S::Error> {
        const X_Z1_Z2_COMMAND: [u8; 7] = [
            GET_X_POSITION,
            0,
            GET_Z1_POSITION,
            0,
            GET_Z2_POSITION_AND_POWER_DOWN,
            0,
            0,
        ];
        // I'm ignoring the propagation delay "tDO". Hopefully that's ok.
        self.spi.transaction(&mut [
            Operation::DelayNs(T_CSS),
            Operation::Transfer(
                &mut self.buffer[0..7],
                &cfg_select! {
                    feature = "nrf" => { X_Z1_Z2_COMMAND.clone() }
                        _ => { X_Z1_Z2_COMMAND }
                },
            ),
        ])?;

        let x = f32::from(u16::from(self.buffer[1]) << 5 | u16::from(self.buffer[2]) >> 3);
        let z1 = f32::from(u16::from(self.buffer[3]) << 5 | u16::from(self.buffer[4]) >> 3);
        let z2 = f32::from(u16::from(self.buffer[5]) << 5 | u16::from(self.buffer[6]) >> 3);
        Ok(calculate_resistance(self.x_plate_resistance, x, z1, z2))
    }
}

impl<S, D, P> Xpt2046<'_, S, Calibration<'_, D, P>>
where
    S: SpiDevice,
    D: DrawTarget<Color = Rgb565> + OriginDimensions,
    P: Wait + InputPin,
{
    /// Performs 3-point calibration to find the coefficients that map touchscreen coordinates to display coordinates.
    ///
    /// You must specify:
    /// - the maximum Z resistance (Ohms) which is considered a valid press.
    ///   You can find the resistance of a touch using [`resistance`](Self::resistance).
    ///
    /// This method requires real-world interaction with the touchscreen.
    /// You will have to press each of the 3 targets that show up, ideally with a stylus.
    ///
    /// If the points don't change after pressing them, you need to press again with more pressure or raise the maximum resistance.
    ///
    /// Note that if the display width or height is too large, precision will be lost when converting target coordinates to [`f32`].
    ///
    /// # Errors
    /// Returns an error if:
    /// - the target coordinates do not fit in a [`Point`].
    /// - the display fails to draw.
    /// - the interrupt pin fails to wait.
    /// - the SPI device fails a transaction.
    ///
    /// More information about each error case can be found in [the enum](calibration::Error).
    #[allow(clippy::similar_names)]
    pub async fn three_point_calibration(
        &mut self,
        max_z_resistance: f32,
    ) -> Result<Coefficients, calibration::Error<D::Error, P::Error, S::Error>> {
        let dimensions = self.mode.display.size();
        let (width, height) = (dimensions.width, dimensions.height);
        // We need three non-collinear points for a good calibration (TI Calibration in touch-screen systems).
        // - (1/4 of width, 1/2 of height)
        // - (3/4 of width, 1/4 of height)
        // - (3/4 of width, 3/4 of height)
        let target_1 = Target::new(width >> 2, height >> 1);
        let target_2 = Target::new((width >> 2).wrapping_mul(3), height >> 2);
        let target_3 = Target::new((width >> 2).wrapping_mul(3), (height >> 2).wrapping_mul(3));
        let touch_1 = self
            .data_point(target_1.try_into()?, max_z_resistance)
            .await?;
        let touch_2 = self
            .data_point(target_2.try_into()?, max_z_resistance)
            .await?;
        let touch_3 = self
            .data_point(target_3.try_into()?, max_z_resistance)
            .await?;
        // Perform lossy conversion to f32
        let target_1 = TargetF32::from(target_1);
        let target_2 = TargetF32::from(target_2);
        let target_3 = TargetF32::from(target_3);
        // Use Cramer's rule to find the coefficients.
        // Source: https://www.ti.com/lit/an/slyt277/slyt277.pdf
        let touch_x = Vec3::new(touch_1.x, touch_2.x, touch_3.x);
        let touch_y = Vec3::new(touch_1.y, touch_2.y, touch_3.y);
        let target_x = Vec3::new(target_1.x, target_2.x, target_3.x);
        let target_y = Vec3::new(target_1.y, target_2.y, target_3.y);

        let delta = Mat3::from_cols(touch_x, touch_y, Vec3::ONE).determinant();
        let delta_x_1 = Mat3::from_cols(target_x, touch_y, Vec3::ONE).determinant();
        let delta_x_2 = Mat3::from_cols(touch_x, target_x, Vec3::ONE).determinant();
        let delta_x_3 = Mat3::from_cols(touch_x, touch_y, target_x).determinant();
        let delta_y_1 = Mat3::from_cols(target_y, touch_y, Vec3::ONE).determinant();
        let delta_y_2 = Mat3::from_cols(touch_x, target_y, Vec3::ONE).determinant();
        let delta_y_3 = Mat3::from_cols(touch_x, touch_y, target_y).determinant();

        let alpha_x = delta_x_1 / delta;
        let beta_x = delta_x_2 / delta;
        let delta_x = delta_x_3 / delta;
        let alpha_y = delta_y_1 / delta;
        let beta_y = delta_y_2 / delta;
        let delta_y = delta_y_3 / delta;
        Ok(Coefficients {
            alpha_x,
            beta_x,
            delta_x,
            alpha_y,
            beta_y,
            delta_y,
        })
    }

    /// Gets one data point for calibration.
    async fn data_point(
        &mut self,
        target: Point,
        max_z_resistance: f32,
    ) -> Result<TouchF32, calibration::Error<D::Error, P::Error, S::Error>> {
        // Clear the display
        self.mode
            .display
            .clear(Rgb565::WHITE)
            .map_err(calibration::Error::DrawFailed)?;
        // Draw the target
        let rect = Rectangle::with_center(target, Size::new_equal(5));
        rect.into_styled(PrimitiveStyle::with_fill(RgbColor::RED))
            .draw(self.mode.display)
            .map_err(calibration::Error::DrawFailed)?;
        // Get the touch data
        // A new press is required to make sure the user has moved the stylus.
        match self
            .wait_for_hard_press_raw(true, true, max_z_resistance)
            .await
        {
            Ok(touch) => Ok(touch.into()),
            Err(err) => Err(err.into()),
        }
    }
}

impl<S, M> Xpt2046<'_, S, M>
where
    S: SpiDevice,
    M: HasCoefficients,
{
    /// Returns a point regardless of whether the touchscreen is being touched.
    ///
    /// The point is in display coordinates.
    ///
    /// # Errors
    /// Returns an error if the SPI transaction fails.
    pub fn point(&mut self) -> Result<Point, S::Error> {
        // I'm ignoring the propagation delay "tDO". Hopefully that's ok.
        self.spi.transaction(&mut [
            Operation::DelayNs(T_CSS),
            Operation::Transfer(
                &mut self.buffer[0..5],
                &cfg_select! {
                    feature = "nrf" => { X_Y_COMMAND.clone() }
                        _ => { X_Y_COMMAND }
                },
            ),
        ])?;

        let x = u16::from(self.buffer[1]) << 5 | u16::from(self.buffer[2]) >> 3;
        let y = u16::from(self.buffer[3]) << 5 | u16::from(self.buffer[4]) >> 3;

        Ok(map_coordinates(Touch::new(x, y), self.mode.coefficients()))
    }

    /// Returns a point and Z resistance regardless of whether the touchscreen is being touched.
    ///
    /// The point is in display coordinates and the resistance is in Ohms.
    ///
    /// # Errors
    /// Returns an error if the SPI transaction fails.
    pub fn point_and_resistance(&mut self) -> Result<(Point, f32), S::Error> {
        // I'm ignoring the propagation delay "tDO". Hopefully that's ok.
        self.spi.transaction(&mut [
            Operation::DelayNs(T_CSS),
            Operation::Transfer(
                self.buffer,
                &cfg_select! {
                    feature = "nrf" => { X_Y_Z1_Z2_COMMAND.clone() }
                        _ => { X_Y_Z1_Z2_COMMAND }
                },
            ),
        ])?;

        let x = u16::from(self.buffer[1]) << 5 | u16::from(self.buffer[2]) >> 3;
        let y = u16::from(self.buffer[3]) << 5 | u16::from(self.buffer[4]) >> 3;
        let z1 = f32::from(u16::from(self.buffer[5]) << 5 | u16::from(self.buffer[6]) >> 3);
        let z2 = f32::from(u16::from(self.buffer[7]) << 5 | u16::from(self.buffer[8]) >> 3);
        let resistance = calculate_resistance(self.x_plate_resistance, f32::from(x), z1, z2);
        Ok((
            map_coordinates(Touch::new(x, y), self.mode.coefficients()),
            resistance,
        ))
    }
}

impl<S, P> Xpt2046<'_, S, Interrupt<P>>
where
    S: SpiDevice,
    P: Wait + InputPin,
{
    /// Waits for contact with the touch-screen, and then returns the point where the screen is touched.
    ///
    /// The point is in display coordinates.
    ///
    /// You must specify whether a new press is required or not.
    ///
    /// Note that this method provides less accurate touch data than one that waits for a high pressure touch,
    /// such as [`wait_for_hard_press`](Self::wait_for_hard_press).
    ///
    /// # Errors
    /// Returns an error if:
    /// - The interrupt pin fails to wait.
    /// - The SPI device fails a transaction.
    pub async fn wait_for_press(
        &mut self,
        new_press: bool,
    ) -> Result<Point, touch::Error<P::Error, S::Error>> {
        if new_press {
            // Wait for a new press
            self.mode
                .pin
                .wait_for_falling_edge()
                .await
                .map_err(touch::Error::PinFailed)?;
        } else {
            // Wait for contact
            self.mode
                .pin
                .wait_for_low()
                .await
                .map_err(touch::Error::PinFailed)?;
        }
        self.point().map_err(touch::Error::SpiTransactionFailed)
    }

    /// Waits for contact with the touch-screen with a low enough resistance, and then returns the point where the screen is touched.
    ///
    /// The point is in display coordinates.
    ///
    /// You must specify:
    /// - whether a new press is required.
    /// - whether [algebraic float operators](https://doc.rust-lang.org/core/primitive.f32.html#algebraic-operators)
    ///   are allowed when calculating resistance.
    /// - the maximum Z resistance which is considered a valid press.
    ///
    /// # Errors
    /// Returns an error if:
    /// - the interrupt pin fails to wait.
    /// - the SPI device fails a transaction.
    pub async fn wait_for_hard_press(
        &mut self,
        new_press: bool,
        algebraic_operators: bool,
        max_z_resistance: f32,
    ) -> Result<Point, touch::Error<P::Error, S::Error>> {
        self.wait_for_hard_press_raw(new_press, algebraic_operators, max_z_resistance)
            .await
            .map(|touch| map_coordinates(touch, self.mode.coefficients))
    }

    /// Waits for contact and release with the touch-screen,
    /// and then returns the last point where the screen was touched with a low enough resistance (if it ever was).
    ///
    /// The point is in display coordinates.
    ///
    /// You must specify:
    /// - whether a new press is required.
    /// - whether [algebraic float operators](https://doc.rust-lang.org/core/primitive.f32.html#algebraic-operators)
    ///   are allowed when calculating resistance.
    /// - the maximum Z resistance which is considered a valid press.
    ///
    /// # Errors
    /// Returns an error if:
    /// - the interrupt pin fails to wait.
    /// - the SPI device fails a transaction.
    pub async fn wait_for_press_and_release(
        &mut self,
        new_press: bool,
        algebraic_operators: bool,
        max_z_resistance: f32,
    ) -> Result<Option<Point>, touch::Error<P::Error, S::Error>> {
        if new_press {
            // Wait for a new press
            self.mode
                .pin
                .wait_for_falling_edge()
                .await
                .map_err(touch::Error::PinFailed)?;
        } else {
            // Wait for contact
            self.mode
                .pin
                .wait_for_low()
                .await
                .map_err(touch::Error::PinFailed)?;
        }
        let mut last_point = None;
        loop {
            // I'm ignoring the propagation delay "tDO". Hopefully that's ok.
            self.spi
                .transaction(&mut [
                    Operation::DelayNs(T_CSS),
                    Operation::Transfer(
                        self.buffer,
                        &cfg_select! {
                            feature = "nrf" => { X_Y_Z1_Z2_COMMAND.clone() }
                                _ => { X_Y_Z1_Z2_COMMAND }
                        },
                    ),
                ])
                .map_err(touch::Error::SpiTransactionFailed)?;
            let x = u16::from(self.buffer[1]) << 5 | u16::from(self.buffer[2]) >> 3;
            let z1 = f32::from(u16::from(self.buffer[5]) << 5 | u16::from(self.buffer[6]) >> 3);
            let z2 = f32::from(u16::from(self.buffer[7]) << 5 | u16::from(self.buffer[8]) >> 3);
            let resistance = if algebraic_operators {
                algebraic_calculate_resistance(self.x_plate_resistance, f32::from(x), z1, z2)
            } else {
                calculate_resistance(self.x_plate_resistance, f32::from(x), z1, z2)
            };
            if resistance <= max_z_resistance {
                let y = u16::from(self.buffer[3]) << 5 | u16::from(self.buffer[4]) >> 3;
                last_point = Some(map_coordinates(Touch::new(x, y), self.mode.coefficients));
            }
            // Only poll while the screen is touched
            if self.mode.pin.is_high().map_err(touch::Error::PinFailed)? {
                return Ok(last_point);
            }
        }
    }

    /// Waits for the touchscreen to be released.
    ///
    /// # Errors
    /// Returns an error if the interrupt pin fails to wait.
    pub async fn wait_for_release(&mut self) -> Result<(), touch::Error<P::Error, S::Error>> {
        self.mode
            .pin
            .wait_for_high()
            .await
            .map_err(touch::Error::PinFailed)
    }
}

impl<S, M> Xpt2046<'_, S, M>
where
    S: SpiDevice,
    M: HasPin,
{
    /// Waits for contact with the touch-screen with a low enough resistance, and then returns the point where the screen is touched.
    ///
    /// The point is in touch-screen coordinates.
    ///
    /// You must specify:
    /// - whether a new press is required.
    /// - whether [algebraic float operators](https://doc.rust-lang.org/core/primitive.f32.html#algebraic-operators)
    ///   are allowed when calculating resistance.
    /// - the maximum Z resistance which is considered a valid press.
    ///
    /// # Errors
    /// Returns an error if:
    /// - the interrupt pin fails to wait.
    /// - the SPI device fails a transaction.
    pub async fn wait_for_hard_press_raw(
        &mut self,
        new_press: bool,
        algebraic_operators: bool,
        max_z_resistance: f32,
    ) -> Result<Touch, touch::Error<<M::Pin as ErrorType>::Error, S::Error>> {
        let pin = self.mode.pin();
        if new_press {
            // Wait for a new press
            pin.wait_for_falling_edge()
                .await
                .map_err(touch::Error::PinFailed)?;
        } else {
            // Wait for contact
            pin.wait_for_low().await.map_err(touch::Error::PinFailed)?;
        }
        loop {
            // I'm ignoring the propagation delay "tDO". Hopefully that's ok.
            self.spi
                .transaction(&mut [
                    Operation::DelayNs(T_CSS),
                    Operation::Transfer(
                        self.buffer,
                        &cfg_select! {
                            feature = "nrf" => { X_Y_Z1_Z2_COMMAND.clone() }
                                _ => { X_Y_Z1_Z2_COMMAND }
                        },
                    ),
                ])
                .map_err(touch::Error::SpiTransactionFailed)?;
            let x = u16::from(self.buffer[1]) << 5 | u16::from(self.buffer[2]) >> 3;
            let z1 = f32::from(u16::from(self.buffer[5]) << 5 | u16::from(self.buffer[6]) >> 3);
            let z2 = f32::from(u16::from(self.buffer[7]) << 5 | u16::from(self.buffer[8]) >> 3);
            let resistance = if algebraic_operators {
                algebraic_calculate_resistance(self.x_plate_resistance, f32::from(x), z1, z2)
            } else {
                calculate_resistance(self.x_plate_resistance, f32::from(x), z1, z2)
            };
            if resistance <= max_z_resistance {
                let y = u16::from(self.buffer[3]) << 5 | u16::from(self.buffer[4]) >> 3;
                return Ok(Touch::new(x, y));
            }
            // Only poll while the screen is touched
            if pin.is_high().map_err(touch::Error::PinFailed)? {
                // Wait for contact
                pin.wait_for_low().await.map_err(touch::Error::PinFailed)?;
            }
        }
    }
}

impl<S, M> Xpt2046<'_, S, M> {
    /// Returns the fields of the driver.
    pub fn destruct(self) -> (S, M) {
        (self.spi, self.mode)
    }
}

/// Maps touch-screen coordinates to display coordinates.
///
/// Performs [`f32`] arithmetic and rounds to the nearest integer at the end.
#[must_use]
pub fn map_coordinates(touch: Touch, coefficients: &Coefficients) -> Point {
    let touch_x = f32::from(touch.x);
    let touch_y = f32::from(touch.y);
    let x = coefficients.alpha_x * touch_x + coefficients.beta_x * touch_y + coefficients.delta_x;
    let y = coefficients.alpha_y * touch_x + coefficients.beta_y * touch_y + coefficients.delta_y;
    let vec = Vec2::new(x, y).round().as_ivec2();
    Point::new(vec.x, vec.y)
}

/// Calculates the Z resistance.
#[must_use]
pub const fn calculate_resistance(x_plate_resistance: f32, x: f32, z1: f32, z2: f32) -> f32 {
    // Source: Equation 3, page 20
    x_plate_resistance * x / 4096. * (z2 / z1 - 1.)
}

/// Calculates the Z resistance using [algebraic float operators](https://doc.rust-lang.org/core/primitive.f32.html#algebraic-operators).
///
/// The result is more optimized, but non-deterministic.
#[must_use]
pub const fn algebraic_calculate_resistance(
    x_plate_resistance: f32,
    x: f32,
    z1: f32,
    z2: f32,
) -> f32 {
    // Source: Equation 3, page 20
    x_plate_resistance
        .algebraic_mul(x)
        .algebraic_div(4096.)
        .algebraic_mul(z2.algebraic_div(z1).algebraic_sub(1.))
}
