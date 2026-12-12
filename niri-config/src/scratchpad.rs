//! nuri(scratchpad): the `scratchpad "name" { … }` config section (nuri only, see
//! `docs/nuri/scratchpads.md`).

use knuffel::errors::DecodeError;

use crate::animations::{Animation, WorkspaceSwitchAnim};
use crate::appearance::Color;
use crate::utils::Flag;
use crate::workspace::WorkspaceLayoutPart;
use crate::FloatOrInt;

/// Per-scratchpad settings. A scratchpad needs no section: without one it uses the defaults.
#[derive(knuffel::Decode, Debug, Clone, PartialEq)]
pub struct Scratchpad {
    #[knuffel(argument)]
    pub name: String,
    /// Share of the usable height the scratchpad's windows get.
    #[knuffel(child, unwrap(argument))]
    pub height: Option<ScratchpadHeight>,
    /// Share of the usable width the scratchpad's windows get, centred.
    #[knuffel(child, unwrap(argument))]
    pub width: Option<ScratchpadWidth>,
    /// Where a band with a reduced height sits in the usable height.
    #[knuffel(child, unwrap(argument))]
    pub position: Option<ScratchpadPosition>,
    /// Color of the backdrop that dims the workspace underneath; its alpha is the dimming.
    #[knuffel(child)]
    pub backdrop_color: Option<Color>,
    /// Show it by sliding it down from above the screen (a drop-down console) instead of the
    /// fade.
    #[knuffel(child)]
    pub slide_from_top: Option<Flag>,
    /// Whether a click or tap on the backdrop hides it (the default). An explicit bool, like
    /// upstream's default-true options (`open-focused false`): a flag would default to false.
    #[knuffel(child, unwrap(argument))]
    pub hide_on_backdrop_click: Option<bool>,
    /// Command to run when the scratchpad is shown while it has no windows.
    #[knuffel(child, unwrap(arguments))]
    pub spawn_when_empty: Option<Vec<String>>,
    /// The same layout overrides a named workspace accepts.
    #[knuffel(child)]
    pub layout: Option<WorkspaceLayoutPart>,
}

/// A share of the height: greater than 0, at most 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScratchpadHeight(pub f64);

/// A share of the width: greater than 0, at most 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScratchpadWidth(pub f64);

/// Where a band with a reduced height sits in the usable height.
#[derive(knuffel::DecodeScalar, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ScratchpadPosition {
    #[default]
    Center,
    Top,
    Bottom,
}

/// The `scratchpad-open-close` animation: showing and hiding a scratchpad, the fade and the
/// slide. It defaults to, and is parsed like, `workspace-switch`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScratchpadOpenCloseAnim(pub Animation);

impl Default for ScratchpadOpenCloseAnim {
    fn default() -> Self {
        Self(WorkspaceSwitchAnim::default().0)
    }
}

impl<S> knuffel::Decode<S> for ScratchpadOpenCloseAnim
where
    S: knuffel::traits::ErrorSpan,
{
    fn decode_node(
        node: &knuffel::ast::SpannedNode<S>,
        ctx: &mut knuffel::decode::Context<S>,
    ) -> Result<Self, DecodeError<S>> {
        // The same parameters and defaults as workspace-switch, which it used before it had
        // its own entry.
        Ok(Self(WorkspaceSwitchAnim::decode_node(node, ctx)?.0))
    }
}

impl Scratchpad {
    pub const DEFAULT_HEIGHT: f64 = 1.;
    pub const DEFAULT_WIDTH: f64 = 1.;
    pub const DEFAULT_BACKDROP_COLOR: Color = Color::from_array_unpremul([0., 0., 0., 0.4]);

    /// A scratchpad with the default settings.
    pub fn with_defaults(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            height: None,
            width: None,
            position: None,
            backdrop_color: None,
            slide_from_top: None,
            hide_on_backdrop_click: None,
            spawn_when_empty: None,
            layout: None,
        }
    }

    pub fn height(&self) -> f64 {
        self.height.map_or(Self::DEFAULT_HEIGHT, |x| x.0)
    }

    pub fn width(&self) -> f64 {
        self.width.map_or(Self::DEFAULT_WIDTH, |x| x.0)
    }

    pub fn position(&self) -> ScratchpadPosition {
        self.position.unwrap_or_default()
    }

    pub fn backdrop_color(&self) -> Color {
        self.backdrop_color.unwrap_or(Self::DEFAULT_BACKDROP_COLOR)
    }

    pub fn slide_from_top(&self) -> bool {
        self.slide_from_top.is_some_and(|x| x.0)
    }

    pub fn hide_on_backdrop_click(&self) -> bool {
        self.hide_on_backdrop_click.unwrap_or(true)
    }

    /// The command to run when it is shown empty; `None` without one.
    pub fn spawn_when_empty(&self) -> Option<&[String]> {
        self.spawn_when_empty.as_deref().filter(|x| !x.is_empty())
    }
}

/// Adds a parsed `scratchpad` section to the list. A later section with the same name replaces
/// the earlier one, so that a config can override a scratchpad of a file it includes.
pub fn push_scratchpad(list: &mut Vec<Scratchpad>, part: Scratchpad) {
    match list.iter_mut().find(|sp| sp.name == part.name) {
        Some(existing) => *existing = part,
        None => list.push(part),
    }
}

/// Decodes a share: a number greater than 0 and at most 1. `None` after reporting the error.
fn decode_share<S: knuffel::traits::ErrorSpan>(
    val: &knuffel::span::Spanned<knuffel::ast::Literal, S>,
    ctx: &mut knuffel::decode::Context<S>,
    message: &'static str,
) -> Option<f64> {
    let value = match &**val {
        knuffel::ast::Literal::Int(value) => i32::try_from(value).ok().map(f64::from),
        knuffel::ast::Literal::Decimal(value) => f64::try_from(value).ok(),
        _ => None,
    };
    match value {
        Some(value) if value > 0. && value <= 1. => Some(value),
        _ => {
            ctx.emit_error(DecodeError::conversion(val, message));
            None
        }
    }
}

impl<S: knuffel::traits::ErrorSpan> knuffel::DecodeScalar<S> for ScratchpadHeight {
    fn type_check(
        type_name: &Option<knuffel::span::Spanned<knuffel::ast::TypeName, S>>,
        ctx: &mut knuffel::decode::Context<S>,
    ) {
        FloatOrInt::<0, 1>::type_check(type_name, ctx);
    }

    fn raw_decode(
        val: &knuffel::span::Spanned<knuffel::ast::Literal, S>,
        ctx: &mut knuffel::decode::Context<S>,
    ) -> Result<Self, DecodeError<S>> {
        let message = "scratchpad height must be a number greater than 0 and at most 1 \
                       (a share of the usable height)";
        let value = decode_share(val, ctx, message);
        Ok(Self(value.unwrap_or(Scratchpad::DEFAULT_HEIGHT)))
    }
}

impl<S: knuffel::traits::ErrorSpan> knuffel::DecodeScalar<S> for ScratchpadWidth {
    fn type_check(
        type_name: &Option<knuffel::span::Spanned<knuffel::ast::TypeName, S>>,
        ctx: &mut knuffel::decode::Context<S>,
    ) {
        FloatOrInt::<0, 1>::type_check(type_name, ctx);
    }

    fn raw_decode(
        val: &knuffel::span::Spanned<knuffel::ast::Literal, S>,
        ctx: &mut knuffel::decode::Context<S>,
    ) -> Result<Self, DecodeError<S>> {
        let message = "scratchpad width must be a number greater than 0 and at most 1 \
                       (a share of the usable width)";
        let value = decode_share(val, ctx, message);
        Ok(Self(value.unwrap_or(Scratchpad::DEFAULT_WIDTH)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, PresetSize};

    #[test]
    fn parse_section_and_rule() {
        let config = Config::parse_mem(
            r##"
            scratchpad "console" {
                height 0.5
                width 0.7
                position "top"
                backdrop-color "#00000033"
                slide-from-top
                hide-on-backdrop-click false
                spawn-when-empty "foot" "--app-id" "console"
                layout {
                    always-center-single-column
                    default-column-width { proportion 0.5; }
                }
            }
            scratchpad "music"

            window-rule {
                match app-id="^console$"
                open-in-scratchpad "console"
            }
            "##,
        )
        .unwrap();

        let [console, music] = &config.nuri_scratchpads[..] else {
            panic!("{:?}", config.nuri_scratchpads);
        };
        assert_eq!(console.name, "console");
        assert_eq!(console.height(), 0.5);
        assert_eq!(console.width(), 0.7);
        assert_eq!(console.position(), ScratchpadPosition::Top);
        assert_eq!(console.backdrop_color(), Color::from_rgba8_unpremul(0, 0, 0, 0x33));
        assert!(!console.hide_on_backdrop_click());
        let command = ["foot", "--app-id", "console"].map(String::from);
        assert_eq!(console.spawn_when_empty(), Some(&command[..]));
        assert!(console.slide_from_top());
        let layout = &console.layout.as_ref().unwrap().0;
        assert_eq!(layout.always_center_single_column.map(|x| x.0), Some(true));
        assert_eq!(
            layout.default_column_width.map(|x| x.0),
            Some(Some(PresetSize::Proportion(0.5)))
        );

        assert_eq!(*music, Scratchpad::with_defaults("music"));
        assert!(!music.slide_from_top());
        assert_eq!(music.width(), 1.);
        assert_eq!(music.height(), 1.);
        assert_eq!(music.position(), ScratchpadPosition::Center);
        assert_eq!(
            music.backdrop_color(),
            Color::from_array_unpremul([0., 0., 0., 0.4])
        );
        assert!(music.hide_on_backdrop_click());
        assert_eq!(music.spawn_when_empty(), None);

        let rule = &config.window_rules[0];
        assert_eq!(rule.open_in_scratchpad.as_deref(), Some("console"));
        assert_eq!(rule.open_on_workspace, None);
    }

    #[test]
    fn height_of_one_and_integers() {
        let config = Config::parse_mem(r#"scratchpad "a" { height 1; }"#).unwrap();
        assert_eq!(config.nuri_scratchpads[0].height(), 1.);
        let config = Config::parse_mem(r#"scratchpad "a" { height 1.0; }"#).unwrap();
        assert_eq!(config.nuri_scratchpads[0].height(), 1.);
    }

    #[test]
    fn slide_from_top_is_a_flag_that_is_off_by_default() {
        let slide = |body: &str| {
            let text = format!("scratchpad \"a\" {{ {body} }}");
            Config::parse_mem(&text).unwrap().nuri_scratchpads[0].slide_from_top()
        };
        assert!(!slide(""));
        assert!(!slide("height 0.5;"));
        assert!(slide("slide-from-top;"));
        assert!(slide("slide-from-top true;"));
        assert!(!slide("slide-from-top false;"));
    }

    #[test]
    fn hide_on_backdrop_click_is_an_explicit_bool_that_is_true_by_default() {
        let hide = |body: &str| {
            let text = format!("scratchpad \"a\" {{ {body} }}");
            Config::parse_mem(&text).unwrap().nuri_scratchpads[0].hide_on_backdrop_click()
        };
        assert!(hide(""));
        assert!(hide("height 0.5;"));
        assert!(hide("hide-on-backdrop-click true;"));
        assert!(!hide("hide-on-backdrop-click false;"));
        assert!(Scratchpad::with_defaults("a").hide_on_backdrop_click());

        // Not a flag: a bare node would read as "on" while every upstream flag is off by
        // default.
        for body in [
            "hide-on-backdrop-click;",
            "hide-on-backdrop-click \"no\";",
            "hide-on-backdrop-click 0;",
        ] {
            let text = format!("scratchpad \"a\" {{ {body} }}");
            assert!(Config::parse_mem(&text).is_err(), "{text}");
        }
    }

    #[test]
    fn position_values() {
        let position = |body: &str| {
            let text = format!("scratchpad \"a\" {{ {body} }}");
            Config::parse_mem(&text).map(|config| config.nuri_scratchpads[0].position())
        };
        assert_eq!(position("").unwrap(), ScratchpadPosition::Center);
        assert_eq!(position("position \"center\";").unwrap(), ScratchpadPosition::Center);
        assert_eq!(position("position \"top\";").unwrap(), ScratchpadPosition::Top);
        assert_eq!(position("position \"bottom\";").unwrap(), ScratchpadPosition::Bottom);
        for body in ["position;", "position \"left\";", "position top;", "position 1;"] {
            assert!(position(body).is_err(), "{body}");
        }
    }

    #[test]
    fn backdrop_color_replaces_backdrop_opacity() {
        let color = |body: &str| {
            let text = format!("scratchpad \"a\" {{ {body} }}");
            Config::parse_mem(&text).map(|config| config.nuri_scratchpads[0].backdrop_color())
        };
        assert_eq!(
            color("backdrop-color \"#102030\";").unwrap(),
            Color::from_rgba8_unpremul(0x10, 0x20, 0x30, 0xff)
        );
        assert_eq!(
            color("backdrop-color \"#10203080\";").unwrap(),
            Color::from_rgba8_unpremul(0x10, 0x20, 0x30, 0x80)
        );
        assert_eq!(color("backdrop-color \"transparent\";").unwrap().a, 0.);
        assert!(color("backdrop-color \"nonsense\";").is_err());
        assert!(color("backdrop-color;").is_err());
        // The old option is gone, not kept beside the new one.
        assert!(color("backdrop-opacity 0.2;").is_err());
    }

    #[test]
    fn spawn_when_empty_takes_a_command_and_its_arguments() {
        let command = |body: &str| {
            let text = format!("scratchpad \"a\" {{ {body} }}");
            let config = Config::parse_mem(&text).unwrap();
            config.nuri_scratchpads[0].spawn_when_empty().map(<[_]>::to_vec)
        };
        assert_eq!(command(""), None);
        assert_eq!(command("spawn-when-empty \"foot\";"), Some(vec!["foot".to_owned()]));
        assert_eq!(
            command("spawn-when-empty \"sh\" \"-c\" \"foot -a console\";"),
            Some(["sh", "-c", "foot -a console"].map(String::from).to_vec())
        );
        // Without a command it is as if it were not there.
        assert_eq!(command("spawn-when-empty;"), None);
        assert!(Config::parse_mem(r#"scratchpad "a" { spawn-when-empty 1; }"#).is_err());
    }

    #[test]
    fn scratchpad_open_close_animation() {
        use crate::animations::{Curve, EasingParams, Kind};

        // The default is workspace-switch's default.
        let config = Config::parse_mem("").unwrap();
        assert_eq!(
            config.animations.scratchpad_open_close.0,
            WorkspaceSwitchAnim::default().0
        );
        // And setting workspace-switch does not change it.
        let config = Config::parse_mem("animations { workspace-switch { off; }; }").unwrap();
        assert!(!config.animations.scratchpad_open_close.0.off);

        let config = Config::parse_mem(
            r#"animations { scratchpad-open-close { duration-ms 150; curve "ease-out-cubic"; }; }"#,
        )
        .unwrap();
        assert_eq!(
            config.animations.scratchpad_open_close.0,
            Animation {
                off: false,
                kind: Kind::Easing(EasingParams {
                    duration_ms: 150,
                    curve: Curve::EaseOutCubic,
                }),
            }
        );
        assert!(!config.animations.workspace_switch.0.off);

        let config = Config::parse_mem("animations { scratchpad-open-close { off; }; }").unwrap();
        assert!(config.animations.scratchpad_open_close.0.off);
        let config = Config::parse_mem(
            "animations { scratchpad-open-close { spring damping-ratio=0.8 stiffness=600 epsilon=0.001; }; }",
        )
        .unwrap();
        assert!(matches!(
            config.animations.scratchpad_open_close.0.kind,
            Kind::Spring(params) if params.stiffness == 600
        ));
        assert!(Config::parse_mem("animations { scratchpad-open-close { bogus; }; }").is_err());
    }

    #[test]
    fn invalid_heights_are_rejected() {
        for height in ["0", "0.0", "-0.5", "1.5", "2", "\"half\"", "true"] {
            let text = format!("scratchpad \"a\" {{ height {height}; }}");
            let err = Config::parse_mem(&text).unwrap_err();
            let report = format!("{:?}", miette::Report::new(err));
            assert!(
                report.contains("greater than 0 and at most 1"),
                "height {height}: {report}"
            );
        }
    }

    #[test]
    fn width_of_one_and_integers() {
        let config = Config::parse_mem(r#"scratchpad "a" { width 1; }"#).unwrap();
        assert_eq!(config.nuri_scratchpads[0].width(), 1.);
        let config = Config::parse_mem(r#"scratchpad "a" { width 0.25; }"#).unwrap();
        assert_eq!(config.nuri_scratchpads[0].width(), 0.25);
        assert_eq!(config.nuri_scratchpads[0].height(), 1.);
    }

    #[test]
    fn invalid_widths_are_rejected() {
        for width in ["0", "0.0", "-0.5", "1.5", "2", "\"half\"", "true"] {
            let text = format!("scratchpad \"a\" {{ width {width}; }}");
            let err = Config::parse_mem(&text).unwrap_err();
            let report = format!("{:?}", miette::Report::new(err));
            assert!(
                report.contains("scratchpad width must be a number greater than 0 and at most 1"),
                "width {width}: {report}"
            );
        }
    }

    #[test]
    fn invalid_sections_are_rejected() {
        for text in [
            r#"scratchpad { height 0.5; }"#,
            r#"scratchpad "a" { max-aspect-ratio 1.5; }"#,
            r#"scratchpad "a" { backdrop-color 1.5; }"#,
            r#"scratchpad "a" { slide-from-top "yes"; }"#,
            r#"scratchpad "a" { slide-from-bottom; }"#,
            r#"scratchpad "a" { layout { insert-hint { off; }; }; }"#,
        ] {
            assert!(Config::parse_mem(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_later_section_replaces_an_earlier_one() {
        let config = Config::parse_mem(
            r##"
            scratchpad "a" { height 0.5; width 0.5; }
            scratchpad "b"
            scratchpad "a" { backdrop-color "#0000001a"; }
            "##,
        )
        .unwrap();
        let names: Vec<_> = config.nuri_scratchpads.iter().map(|sp| &*sp.name).collect();
        assert_eq!(names, ["a", "b"]);
        // Replaced whole, not merged.
        assert_eq!(config.nuri_scratchpads[0].height(), 1.);
        assert_eq!(config.nuri_scratchpads[0].width(), 1.);
        assert_eq!(
            config.nuri_scratchpads[0].backdrop_color(),
            Color::from_rgba8_unpremul(0, 0, 0, 0x1a)
        );
    }
}
