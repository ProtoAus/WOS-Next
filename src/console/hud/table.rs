// SPDX-License-Identifier: GPL-2.0-or-later
//! The list. A few settings each; the rest stays in the console.
use crate::ui::place::Part;

/// Values are the text the settings are saved with.
#[derive(Clone, Copy)]
pub enum Kind {
    /// 0 and 1.
    Flag,
    /// Each press takes the next.
    Pick(&'static [(&'static str, &'static str)]),
    /// Lowest, highest, step, unit.
    Step(f32, f32, f32, &'static str),
}
pub struct Opt {
    pub name: &'static str,
    pub var: &'static str,
    pub kind: Kind,
    /// Only does something while this is shown.
    pub needs: &'static str,
}
pub struct Row {
    pub name: &'static str,
    /// What the switch turns off together, and back on if it remembers nothing.
    pub switch: &'static [(&'static str, &'static str)],
    pub options: &'static [Opt],
}
/// The row of a part.
pub fn row(part: Part) -> usize {
    match part {
        Part::Timer => 0,
        Part::Speed => 1,
        Part::Strafe => 2,
        Part::Board => 3,
        Part::Boarding => 4,
        Part::Keys | Part::Mouse => 5,
        Part::Fps => 7,
        Part::Net => 8,
        Part::Frames | Part::Budget | Part::Pipeline => 9,
    }
}

const fn opt(name: &'static str, var: &'static str, kind: Kind) -> Opt {
    Opt {
        name,
        var,
        kind,
        needs: "",
    }
}
const SECONDS: Kind = Kind::Step(1., 10., 1., " s");

pub const ROWS: &[Row] = &[
    Row {
        name: "Timer",
        switch: &[("hud_timer", "1")],
        options: &[opt(
            "Show split for",
            "hud_timer_split",
            Kind::Step(0., 20., 1., " s"),
        )],
    },
    Row {
        name: "Speed",
        switch: &[("hud_speed", "1"), ("hud_energy", "1")],
        options: &[
            opt("Show energy", "hud_energy", Kind::Flag),
            Opt {
                needs: "hud_energy",
                ..opt(
                    "Energy as",
                    "hud_energy",
                    Kind::Pick(&[("1", "Height"), ("2", "Speed")]),
                )
            },
            Opt {
                needs: "hud_energy",
                ..opt(
                    "Compare with",
                    "hud_energy_ref",
                    Kind::Pick(&[("0", "Start"), ("1", "Last jump")]),
                )
            },
        ],
    },
    Row {
        name: "Strafe bar",
        switch: &[("hud_strafe", "1")],
        options: &[
            opt(
                "Length",
                "hud_strafe_width",
                Kind::Step(0.25, 3., 0.25, "%"),
            ),
            opt(
                "Thickness",
                "hud_strafe_height",
                Kind::Step(0.5, 5., 0.5, "%"),
            ),
            opt(
                "Sensitivity",
                "hud_strafe_sens",
                Kind::Step(0.5, 8., 0.5, ""),
            ),
            opt("Turn speed numbers", "hud_strafe_rates", Kind::Flag),
        ],
    },
    Row {
        name: "Board rating",
        switch: &[("hud_board", "1")],
        options: &[
            opt("Grade", "hud_board_grade", Kind::Flag),
            opt("Speed kept", "hud_board_kept", Kind::Flag),
            opt("Cost", "hud_board_cost", Kind::Flag),
            opt("Explain numbers", "hud_board_words", Kind::Flag),
            opt("Show for", "hud_board_fade", SECONDS),
        ],
    },
    Row {
        name: "Enter / leave speeds",
        switch: &[("hud_boarding", "1")],
        options: &[
            opt("Enter", "hud_boarding_enter", Kind::Flag),
            opt("Leave", "hud_boarding_leave", Kind::Flag),
            opt("Show for", "hud_boarding_fade", SECONDS),
        ],
    },
    Row {
        name: "Keys and mouse",
        switch: &[("hud_keys", "1"), ("hud_mouse", "1")],
        options: &[
            opt("Show keys", "hud_keys", Kind::Flag),
            opt("Show mouse", "hud_mouse", Kind::Flag),
            opt("Size", "hud_keys_size", Kind::Step(1., 2., 0.25, "%")),
            Opt {
                needs: "hud_mouse",
                ..opt(
                    "Mouse trail",
                    "hud_mouse_trail",
                    Kind::Step(0., 2., 0.25, " s"),
                )
            },
            Opt {
                needs: "hud_mouse",
                ..opt(
                    "Turn across",
                    "hud_mouse_span",
                    Kind::Step(45., 720., 45., " deg"),
                )
            },
        ],
    },
    Row {
        name: "Crosshair",
        switch: &[("hud_crosshair", "1")],
        options: &[],
    },
    Row {
        name: "FPS",
        switch: &[("showfps", "1")],
        options: &[],
    },
    Row {
        name: "Net graph",
        switch: &[("net_graph", "2")],
        options: &[],
    },
    // The two bigger graphs are for the console; the switch hides them too.
    Row {
        name: "Frame graphs",
        switch: &[
            ("r_frametime", "1"),
            ("r_budget", "0"),
            ("r_pipelinehud", "0"),
        ],
        options: &[],
    },
    Row {
        name: "All parts",
        switch: &[("cl_drawhud", "1")],
        options: &[
            opt("Size", "hud_scale", Kind::Step(0.4, 2.5, 0.1, "%")),
            opt("Background", "hud_bg_alpha", Kind::Step(0., 1., 0.1, "%")),
        ],
    },
];
