use embedded_graphics::{
    pixelcolor::Rgb565,
    prelude::{DrawTarget, OriginDimensions},
};
use embedded_hal::{
    digital::InputPin,
    spi::{Operation, SpiDevice},
};
use embedded_hal_async::digital::Wait;

use crate::{T_CSS, Xpt2046, builder::private::Sealed, calibration::Coefficients};

/// The required size of the raw data buffer.
pub const BUFFER_SIZE: usize = 9;

/// The resistance of the X plate in Ohms.
///
/// This can be found by measuring the resistance between the XP and XN pins of the XPT2046.
pub const DEFAULT_X_PLATE_RESISTANCE: f32 = 275.;

/// The coefficients used to convert touch-screen coordinates to display coordinates.
///
/// These coefficients were calculated specifically for an un-rotated 320x240 display and will not work in every case.
pub const DEFAULT_COEFFICIENTS: Coefficients = Coefficients {
    alpha_x: 0.059_408_08,
    beta_x: -0.000_270_036_72,
    delta_x: 3.499_676,
    alpha_y: -0.000_720_097_9,
    beta_y: 0.090_912_364,
    delta_y: -18.22424,
};

/// Allows you to configure the XPT driver.
///
/// At minimum, you will need to provide a [`SpiDevice`] and a buffer to the driver.
///
/// If you plan on using the full capabilities of the driver, such as the pressure-dependent methods in [`Interrupt`],
/// you should consider finding your own X plate resistance and [`Coefficients`].
///
/// The X plate resistance is dependent on your hardware. You can find it yourself by measuring the resistance between the XP and XN pins of the XPT2046.
///
/// [`Coefficients`] are used to map touch-screen coordinates to display coordinates, and are dependent on your hardware and your display orientation. You can find them yourself by running a calibration method like [`three_point_calibration`](crate::Xpt2046::three_point_calibration).
///
/// # Examples
/// Creating a minimal driver:
/// ```
/// use static_cell::ConstStaticCell;
/// use xpt2046_rs::builder::Builder;
///
/// static XPT_BUFFER: ConstStaticCell<[u8; xpt2046_rs::builder::BUFFER_SIZE]> =
///     ConstStaticCell::new([0; _]);
///
/// # use core::convert::Infallible;
/// # struct DummySpiDevice;
/// # impl DummySpiDevice {
/// #     fn new() -> Self {
/// #         Self
/// #     }
/// # }
/// # impl embedded_hal::spi::ErrorType for DummySpiDevice {
/// #     type Error = Infallible;
/// # }
/// # impl<Word> embedded_hal::spi::SpiDevice<Word> for DummySpiDevice
/// # where
/// #     Word: Copy + 'static,
/// # {
/// #     fn transaction(
/// #         &mut self,
/// #         operations: &mut [embedded_hal::spi::Operation<'_, Word>],
/// #     ) -> Result<(), Self::Error> {
/// #         Ok(())
/// #     }
/// # }
/// let spi_device = DummySpiDevice::new();
/// let xpt = Builder::new().try_init(spi_device, XPT_BUFFER.take())?;
/// # Ok::<(), Infallible>(())
/// ```
/// Creating a driver for calibration:
/// ```
/// use static_cell::ConstStaticCell;
/// use xpt2046_rs::builder::Builder;
///
/// static XPT_BUFFER: ConstStaticCell<[u8; xpt2046_rs::builder::BUFFER_SIZE]> =
///     ConstStaticCell::new([0; _]);
/// const X_PLATE_RESISTANCE: f32 = 275.;
///
/// # use core::convert::Infallible;
/// # struct DummySpiDevice;
/// # impl DummySpiDevice {
/// #     fn new() -> Self {
/// #         Self
/// #     }
/// # }
/// # impl embedded_hal::spi::ErrorType for DummySpiDevice {
/// #     type Error = Infallible;
/// # }
/// # impl<Word> embedded_hal::spi::SpiDevice<Word> for DummySpiDevice
/// # where
/// #     Word: Copy + 'static,
/// # {
/// #     fn transaction(
/// #         &mut self,
/// #         operations: &mut [embedded_hal::spi::Operation<'_, Word>],
/// #     ) -> Result<(), Self::Error> {
/// #         Ok(())
/// #     }
/// # }
/// # struct DummyDisplay;
/// # impl DummyDisplay {
/// #     fn new() -> Self {
/// #         Self
/// #     }
/// # }
/// # impl embedded_graphics::geometry::OriginDimensions for DummyDisplay {
/// #     fn size(&self) -> embedded_graphics::geometry::Size {
/// #         unimplemented!()
/// #     }
/// # }
/// # impl embedded_graphics::draw_target::DrawTarget for DummyDisplay {
/// #     type Color = embedded_graphics::pixelcolor::Rgb565;
/// #     type Error = !;
/// #     fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
/// #     where
/// #         I: IntoIterator<Item = embedded_graphics::Pixel<Self::Color>>,
/// #     {
/// #         unimplemented!()
/// #     }
/// # }
/// # struct DummyInput;
/// # impl DummyInput {
/// #     fn new() -> Self {
/// #         Self
/// #     }
/// # }
/// # impl embedded_hal::digital::ErrorType for DummyInput {
/// #     type Error = Infallible;
/// # }
/// # impl embedded_hal_async::digital::Wait for DummyInput {
/// #     async fn wait_for_high(&mut self) -> Result<(), Self::Error> {
/// #         Ok(())
/// #     }
/// #     async fn wait_for_low(&mut self) -> Result<(), Self::Error> {
/// #         Ok(())
/// #     }
/// #     async fn wait_for_rising_edge(&mut self) -> Result<(), Self::Error> {
/// #         Ok(())
/// #     }
/// #     async fn wait_for_falling_edge(&mut self) -> Result<(), Self::Error> {
/// #         Ok(())
/// #     }
/// #     async fn wait_for_any_edge(&mut self) -> Result<(), Self::Error> {
/// #         Ok(())
/// #     }
/// # }
/// let spi_device = DummySpiDevice::new();
/// let mut display = DummyDisplay::new();
/// let pen_irq = DummyInput::new();
/// let xpt = Builder::new()
///     .into_calibration(&mut display, pen_irq)
///     .with_x_plate_resistance(X_PLATE_RESISTANCE)
///     .try_init(spi_device, XPT_BUFFER.take())?;
/// # Ok::<(), Infallible>(())
/// ```
#[derive(Debug)]
pub struct Builder<M> {
    x_plate_resistance: f32,
    mode: M,
}

/// A typestate of the [`Xpt2046`].
///
/// The [`Xpt2046`] will only allow custom commands and reading uncalibrated values.
#[derive(Debug)]
pub struct Raw;
/// A typestate of the [`Xpt2046`].
///
/// The [`Xpt2046`] will provide calibration methods.
#[derive(Debug)]
pub struct Calibration<'a, D, P> {
    pub(crate) display: &'a mut D,
    pub(crate) pin: P,
}
/// A typestate of the [`Xpt2046`].
///
/// The [`Xpt2046`] will
/// - not handle interrupts for you.
/// - allow reading calibrated values using the provided [`Coefficients`].
#[derive(Debug)]
pub struct NoInterrupt {
    pub(crate) coefficients: &'static Coefficients,
}
/// A typestate of the [`Xpt2046`].
///
/// The [`Xpt2046`] will:
/// - take control of a digital input to detect contact.
/// - allow reading calibrated values using the provided [`Coefficients`].
#[derive(Debug)]
pub struct Interrupt<P> {
    pub(crate) coefficients: &'static Coefficients,
    pub(crate) pin: P,
}

impl Builder<Raw> {
    /// Creates a builder.
    ///
    /// The [`Xpt2046`] will be in [`Raw`] mode by default.
    ///
    /// The X plate resistance is defaulted.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            x_plate_resistance: DEFAULT_X_PLATE_RESISTANCE,
            mode: Raw,
        }
    }

    /// Configures the builder to build a driver in [`Calibration`] mode.
    ///
    /// `interrupt_pin` should be connected to the PENIRQ pin on the XPT.
    ///
    /// The [`Xpt2046`] will provide calibration methods.
    #[must_use]
    pub const fn into_calibration<D, P>(
        self,
        display: &mut D,
        interrupt_pin: P,
    ) -> Builder<Calibration<'_, D, P>>
    where
        D: DrawTarget<Color = Rgb565> + OriginDimensions,
        P: Wait,
    {
        Builder {
            x_plate_resistance: self.x_plate_resistance,
            mode: Calibration {
                display,
                pin: interrupt_pin,
            },
        }
    }
    /// Configures the builder to build a driver in [`NoInterrupt`] mode.
    ///
    /// The [`Xpt2046`] will not handle interrupts for you.
    ///
    /// The [`Coefficients`] are defaulted.
    #[must_use]
    pub const fn into_no_interrupt(self) -> Builder<NoInterrupt> {
        Builder {
            x_plate_resistance: DEFAULT_X_PLATE_RESISTANCE,
            mode: NoInterrupt {
                coefficients: &DEFAULT_COEFFICIENTS,
            },
        }
    }

    /// Configures the builder to build a driver in [`Interrupt`] mode.
    ///
    /// The [`Xpt2046`] will take control of a digital input to detect contact.
    ///
    /// `interrupt_pin` should be connected to the PENIRQ pin on the XPT.
    ///
    /// The [`Coefficients`] are defaulted.
    #[must_use]
    pub const fn into_interrupt<P>(self, interrupt_pin: P) -> Builder<Interrupt<P>>
    where
        P: Wait,
    {
        Builder {
            x_plate_resistance: DEFAULT_X_PLATE_RESISTANCE,
            mode: Interrupt {
                coefficients: &DEFAULT_COEFFICIENTS,
                pin: interrupt_pin,
            },
        }
    }
}

impl Default for Builder<Raw> {
    fn default() -> Self {
        Self::new()
    }
}

impl<M> Builder<M>
where
    M: HasCoefficients,
{
    /// Replaces the borrow of [`Coefficients`].
    ///
    /// Coefficients are used to map touch-screen coordinates to display coordinates.
    /// You can obtain them from [`Calibration`] methods.
    ///
    /// The borrow is static to simplify implementation.
    #[must_use]
    pub fn with_coefficients(mut self, coefficients: &'static Coefficients) -> Self {
        self.mode.with_coefficients(coefficients);
        self
    }
}

impl<M> Builder<M> {
    /// Modifies the X plate resistance (Ohms).
    ///
    /// X plate resistance is necessary for calculating Z resistance.
    /// You can find it yourself by measuring the resistance between the XP and XN pins of the XPT2046.
    /// You should get a value around 275 to 300 Ohms.
    #[must_use]
    pub const fn with_x_plate_resistance(mut self, x_plate_resistance: f32) -> Self {
        self.x_plate_resistance = x_plate_resistance;
        self
    }

    /// Enables contact detection by powering down the device, and then returns the driver.
    ///
    /// # SPI Device Requirements
    /// - The SPI clock frequency should be <= 2 MHz [(Page 5)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf). Anything higher will reduce the acccuracy of readings.
    /// - [CPOL and CPHA](https://en.wikipedia.org/wiki/Serial_Peripheral_Interface#Clock_polarity_and_phase) must be 0.
    ///
    /// # Errors
    /// Returns an error if the SPI transaction fails.
    pub fn try_init<S>(
        self,
        mut spi: S,
        buffer: &mut [u8; BUFFER_SIZE],
    ) -> Result<Xpt2046<'_, S, M>, S::Error>
    where
        S: SpiDevice,
    {
        /// Sending a control byte with PD0 low enables `PEN_IRQ`.
        /// We need 3 bytes because `PEN_IRQ` isn't enabled until the the end of the conversion,
        /// which is the falling edge after bit 1 of the data is clocked out of the XPT [(Page 25)](https://web.archive.org/web/20260318055951/https://www.buydisplay.com/download/ic/XPT2046.pdf).
        const INIT_COMMAND: [u8; 3] = [0x80, 0, 0];

        spi.transaction(&mut [
            Operation::DelayNs(T_CSS),
            Operation::Write(&cfg_select! {
                feature = "nrf" => { INIT_COMMAND.clone() }
                    _ => { INIT_COMMAND }
            }),
        ])?;

        Ok(Xpt2046::new(
            spi,
            buffer,
            self.mode,
            self.x_plate_resistance,
        ))
    }
}

/// A trait for driver modes which store [`Coefficients`].
///
/// This trait is sealed and not meant to be implemented outside of the current crate.
pub trait HasCoefficients: Sealed {
    /// Immutably borrows the [`Coefficients`].
    fn coefficients(&self) -> &Coefficients;

    /// Replaces the [`Coefficients`] borrow.
    fn with_coefficients(&mut self, coefficients: &'static Coefficients);
}

impl HasCoefficients for NoInterrupt {
    fn coefficients(&self) -> &Coefficients {
        self.coefficients
    }

    fn with_coefficients(&mut self, coefficients: &'static Coefficients) {
        self.coefficients = coefficients;
    }
}

impl<P> HasCoefficients for Interrupt<P> {
    fn coefficients(&self) -> &Coefficients {
        self.coefficients
    }

    fn with_coefficients(&mut self, coefficients: &'static Coefficients) {
        self.coefficients = coefficients;
    }
}

/// A trait for driver modes which store a pin.
///
/// This trait is sealed and not meant to be implemented outside of the current crate.
pub trait HasPin: Sealed {
    type Pin: Wait + InputPin;

    /// Mutably borrows the pin.
    fn pin(&mut self) -> &mut Self::Pin;
}

impl<D, P> HasPin for Calibration<'_, D, P>
where
    P: Wait + InputPin,
{
    type Pin = P;
    fn pin(&mut self) -> &mut Self::Pin {
        &mut self.pin
    }
}

impl<P> HasPin for Interrupt<P>
where
    P: Wait + InputPin,
{
    type Pin = P;

    fn pin(&mut self) -> &mut Self::Pin {
        &mut self.pin
    }
}

impl<'a, D, P> Calibration<'a, D, P> {
    /// Returns the fields of the mode.
    pub fn destruct(self) -> (&'a mut D, P) {
        (self.display, self.pin)
    }
}

impl<P> Interrupt<P> {
    /// Returns the fields of the mode.
    pub fn destruct(self) -> P {
        self.pin
    }
}

mod private {
    use crate::builder::{Calibration, Interrupt, NoInterrupt, Raw};

    pub trait Sealed {}

    impl Sealed for Raw {}
    impl<D, P> Sealed for Calibration<'_, D, P> {}
    impl Sealed for NoInterrupt {}
    impl<P> Sealed for Interrupt<P> {}
}
