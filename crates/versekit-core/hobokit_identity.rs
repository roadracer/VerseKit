// VerseKit — companion for Star Citizen.
// Copyright (C) 2026 HoboKit contributors
//
// SPDX-License-Identifier: GPL-3.0-only
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, version 3.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

pub const HOBOKIT_NAME: &str = "HoboKit";
pub const HOBOKIT_PRODUCT_VERSION: &str = "1.0.0";

pub fn hobokit_version() -> String {
    if cfg!(feature = "test-build") { format!("{HOBOKIT_PRODUCT_VERSION}-dev") } else { HOBOKIT_PRODUCT_VERSION.into() }
}

// Together with the workspace version, orders signed updates and Windows installations.
pub const HOBOKIT_REVISION: u32 = 14;
