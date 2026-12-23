// SPDX-License-Identifier: MPL-2.0
//! The colours of palettes: textures whose upper left quarter is 8 by 8 cells of one colour each. The rest of such a texture
//! holds small pictures.

use crate::mesh::Paint;

/// The number of a cell. What it looks like is told by [`COLOURS`], or by the livery of a vehicle.
pub mod cell {
    pub const WHITE: u8 = 0;
    pub const CREAM: u8 = 1;
    pub const LIGHT_GREY: u8 = 2;
    pub const GREY: u8 = 3;
    pub const DARK_GREY: u8 = 4;
    pub const BLACK: u8 = 5;
    pub const STEEL: u8 = 6;
    pub const RUST: u8 = 7;
    pub const RED: u8 = 8;
    pub const YELLOW: u8 = 9;
    pub const GREEN: u8 = 10;
    pub const BLUE: u8 = 11;
    pub const ORANGE: u8 = 12;
    pub const BROWN: u8 = 13;
    pub const DARK_BROWN: u8 = 14;
    pub const SAND: u8 = 15;
    pub const RED_LAMP: u8 = 16;
    pub const GREEN_LAMP: u8 = 17;
    pub const ORANGE_LAMP: u8 = 18;
    pub const WHITE_LAMP: u8 = 19;
    pub const LAMP_OFF: u8 = 20;
    pub const WARM_LIGHT: u8 = 21;
    pub const WINDOW_DARK: u8 = 22;
    pub const RUBBER: u8 = 23;
    /// The colours of a livery.
    pub const BODY: u8 = 24;
    pub const BODY_LOW: u8 = 25;
    pub const STRIPE: u8 = 26;
    pub const ROOF: u8 = 27;
    pub const DOOR: u8 = 28;
    pub const FRONT: u8 = 29;
    pub const UNDERFRAME: u8 = 30;
    pub const WHEEL: u8 = 31;
    pub const FLOOR: u8 = 32;
    pub const PANEL: u8 = 33;
    pub const CEILING: u8 = 34;
    pub const SEAT: u8 = 35;
    pub const SEAT_BACK: u8 = 36;
    pub const RAIL: u8 = 37;
    pub const DESK: u8 = 38;
    pub const DIAL: u8 = 39;
    pub const WOOD: u8 = 40;
    pub const PLASTER: u8 = 41;
    pub const PLASTER_WARM: u8 = 42;
    pub const PLASTER_GREEN: u8 = 43;
    pub const PLINTH: u8 = 44;
    pub const DOOR_WOOD: u8 = 45;
    pub const CONCRETE: u8 = 46;
    pub const SIGNAL_GREY: u8 = 47;
    /// Glass one looks through; only the skins of vehicles have it.
    pub const GLASS: u8 = 48;
}

/// What the cells look like in the scenery.
pub const COLOURS: [[u8; 3]; 48] = [
    [236, 236, 230],
    [232, 220, 186],
    [186, 188, 188],
    [132, 134, 136],
    [72, 74, 78],
    [28, 28, 30],
    [150, 154, 158],
    [116, 74, 50],
    [186, 34, 30],
    [236, 190, 32],
    [44, 110, 58],
    [36, 78, 140],
    [226, 118, 28],
    [122, 82, 50],
    [74, 52, 38],
    [200, 180, 138],
    [255, 40, 28],
    [40, 255, 110],
    [255, 170, 30],
    [255, 252, 236],
    [38, 40, 44],
    [255, 226, 160],
    [44, 54, 64],
    [40, 40, 42],
    // a vehicle without a livery is grey
    [140, 142, 146],
    [100, 102, 106],
    [200, 200, 200],
    [96, 100, 104],
    [150, 152, 156],
    [170, 172, 176],
    [48, 48, 50],
    [88, 80, 76],
    [96, 92, 88],
    [214, 210, 198],
    [232, 230, 222],
    [92, 60, 116],
    [74, 48, 96],
    [206, 168, 40],
    [70, 76, 80],
    [18, 20, 22],
    [150, 106, 62],
    [226, 216, 196],
    [228, 196, 140],
    [178, 200, 168],
    [112, 108, 104],
    [96, 60, 38],
    [176, 174, 168],
    [92, 98, 102],
];

/// One colour of a palette.
pub const fn paint(cell: u8) -> Paint {
    Paint::Cell(cell)
}

/// A rectangle of a texture `size` pixels wide and high, given as in a picture: left, top, right, bottom.
pub fn piece(size: (f64, f64), [l, t, r, b]: [f64; 4]) -> Paint {
    Paint::Piece([l / size.0, 1.0 - b / size.1, r / size.0, 1.0 - t / size.1])
}
