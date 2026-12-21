// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! Where Aronde and its business frameworks are published: GitHub.
//! The only place to change if the hosting moves; the release script
//! (scripts/release.sh) reads the repository from here too.

/// Web address: archives and release files.
pub const URL: &str = "https://github.com";

/// API address: latest commit of a branch, latest release.
pub const API: &str = "https://api.github.com";

/// Repository of the binaries (releases).
pub const APP: &str = "noesya/aronde";

/// Repository of the business frameworks.
pub const FRAMEWORKS: &str = "noesya/aronde-metiers";
