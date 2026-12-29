//! Linux: running the system's own programs, and shortcuts on GNOME.
//!
//! A Wayland session does not let apps grab keys. GNOME (Ubuntu's desktop) has its own list
//! of custom shortcuts instead, the one in Settings → Keyboard: LangSweet adds its entries
//! there, each running `langsweet --<flag>`, which reaches this process through the single
//! instance plugin. Only entries under [`OWN_PREFIX`] are ever written or removed.

use std::process::Command;

use crate::features::ShortcutSpec;

const LIST_SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const LIST_KEY: &str = "custom-keybindings";
const OWN_PREFIX: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/langsweet-";

/// A program of the system. An AppImage points these variables at its own libraries, which
/// the system's programs must not load.
pub fn system_command(program: &str) -> Command {
    let mut command = Command::new(program);
    if std::env::var_os("APPIMAGE").is_some() {
        for name in ["LD_LIBRARY_PATH", "LD_PRELOAD", "GSETTINGS_SCHEMA_DIR", "GIO_MODULE_DIR", "GIO_EXTRA_MODULES"] {
            command.env_remove(name);
        }
    }
    command
}

/// Whether this is a GNOME session with `gsettings` and the custom shortcuts list.
pub fn gnome_shortcuts() -> bool {
    static AVAILABLE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        desktop.split(':').any(|name| name.eq_ignore_ascii_case("gnome")) && read_list().is_ok()
    });
    *AVAILABLE
}

/// Makes GNOME's list hold exactly `specs` as LangSweet's entries, and tells for each one
/// whether it is there. A combination another custom shortcut uses is left to that one.
pub fn register(specs: &[ShortcutSpec]) -> Vec<Result<(), String>> {
    let list = match read_list() {
        Ok(list) => list,
        Err(error) => return specs.iter().map(|_| Err(error.clone())).collect(),
    };
    let others: Vec<String> = list.iter().filter(|path| !path.starts_with(OWN_PREFIX)).cloned().collect();
    let taken: Vec<Taken> = others
        .iter()
        .filter_map(|path| {
            let get = |key| gsettings(&["get", &binding_schema(path), key]).map(|value| unquote(&value)).ok();
            Some(Taken { binding: normalized(&get("binding")?), command: get("command")?.to_lowercase() })
        })
        .collect();

    let mut wanted = others;
    let mut results: Vec<Result<(), String>> = Vec::new();
    for spec in specs {
        let result = add(spec, &taken);
        if let Ok(Some(path)) = &result {
            wanted.push(path.clone());
        }
        results.push(result.map(|_| ()));
    }
    if wanted != list
        && let Err(error) = write_list(&wanted)
    {
        return specs.iter().map(|_| Err(error.clone())).collect();
    }
    results
}

/// Takes LangSweet's entries out of the list; true when there were any.
pub fn unregister() -> bool {
    let Ok(list) = read_list() else { return false };
    let others: Vec<String> = list.iter().filter(|path| !path.starts_with(OWN_PREFIX)).cloned().collect();
    others.len() != list.len() && write_list(&others).is_ok()
}

/// A custom shortcut that is not ours.
struct Taken {
    binding: String,
    command: String,
}

/// Writes the entry of `spec` and returns its path, to be put in the list; `None` when the
/// user already made the same shortcut by hand.
fn add(spec: &ShortcutSpec, taken: &[Taken]) -> Result<Option<String>, String> {
    let binding = gnome_accelerator(&spec.accelerator).ok_or("GNOME does not know this key.")?;
    let same = normalized(&binding);
    if let Some(other) = taken.iter().find(|other| other.binding == same) {
        return if other.command.contains("langsweet") && other.command.contains(spec.cli_flag) {
            Ok(None)
        } else {
            Err("Another custom shortcut uses this combination.".into())
        };
    }
    let path = format!("{OWN_PREFIX}{}/", spec.id.replace('.', "-"));
    let schema = binding_schema(&path);
    let command = format!("{} {}", shell_quote(&executable()?), spec.cli_flag);
    for (key, value) in [("name", format!("LangSweet: {}", spec.label)), ("command", command), ("binding", binding)] {
        gsettings(&["set", &schema, key, &quote(&value)])?;
    }
    Ok(Some(path))
}

/// What the shortcut runs: the AppImage itself, not the program in its temporary mount.
fn executable() -> Result<String, String> {
    if let Some(path) = std::env::var_os("APPIMAGE") {
        return Ok(path.to_string_lossy().into_owned());
    }
    let path = std::env::current_exe().map_err(|e| e.to_string())?.to_string_lossy().into_owned();
    // The file was replaced by an update while running.
    Ok(path.strip_suffix(" (deleted)").unwrap_or(&path).to_string())
}

fn binding_schema(path: &str) -> String {
    format!("{LIST_SCHEMA}.custom-keybinding:{path}")
}

fn gsettings(args: &[&str]) -> Result<String, String> {
    let output = system_command("gsettings").args(args).output().map_err(|e| format!("gsettings: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(format!("gsettings: {}", String::from_utf8_lossy(&output.stderr).trim()))
    }
}

fn read_list() -> Result<Vec<String>, String> {
    gsettings(&["get", LIST_SCHEMA, LIST_KEY]).map(|value| parse_list(&value))
}

fn write_list(paths: &[String]) -> Result<(), String> {
    let items: Vec<String> = paths.iter().map(|path| quote(path)).collect();
    gsettings(&["set", LIST_SCHEMA, LIST_KEY, &format!("[{}]", items.join(", "))]).map(|_| ())
}

/// The paths in a printed list: `['/a/', '/b/']`, or `@as []` when it is empty.
fn parse_list(value: &str) -> Vec<String> {
    value.split(['\'', '"']).filter(|part| part.starts_with('/')).map(str::to_string).collect()
}

/// A GVariant string literal.
fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn unquote(value: &str) -> String {
    value.trim_matches(['\'', '"']).to_string()
}

fn shell_quote(path: &str) -> String {
    if path.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c)) {
        path.to_string()
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

/// The same for two spellings of one combination ("<Alt><Primary>T", "<Control><Alt>t").
fn normalized(binding: &str) -> String {
    let lower = binding.to_lowercase().replace("<primary>", "<control>").replace("<ctrl>", "<control>");
    let (modifiers, key) = lower.rsplit_once('>').unwrap_or(("", &lower));
    let mut modifiers: Vec<&str> = modifiers.split('>').map(|m| m.trim_start_matches('<')).filter(|m| !m.is_empty()).collect();
    modifiers.sort_unstable();
    format!("{}+{key}", modifiers.join("+"))
}

/// "Alt+KeyT" → "<Alt>t": GTK's syntax, keys named as X keysyms.
fn gnome_accelerator(accelerator: &str) -> Option<String> {
    let mut parts: Vec<&str> = accelerator.split('+').collect();
    let code = parts.pop()?;
    let mut binding = String::new();
    for modifier in parts {
        binding.push_str(match modifier.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "commandorcontrol" | "cmdorctrl" => "<Control>",
            "alt" | "option" => "<Alt>",
            "shift" => "<Shift>",
            "super" | "cmd" | "command" | "meta" => "<Super>",
            _ => return None,
        });
    }
    let named = match code {
        "Space" => "space",
        "Enter" => "Return",
        "Tab" => "Tab",
        "Backspace" => "BackSpace",
        "Minus" => "minus",
        "Equal" => "equal",
        "BracketLeft" => "bracketleft",
        "BracketRight" => "bracketright",
        "Backslash" => "backslash",
        "Semicolon" => "semicolon",
        "Quote" => "apostrophe",
        "Backquote" => "grave",
        "Comma" => "comma",
        "Period" => "period",
        "Slash" => "slash",
        "ArrowUp" => "Up",
        "ArrowDown" => "Down",
        "ArrowLeft" => "Left",
        "ArrowRight" => "Right",
        "PageUp" => "Page_Up",
        "PageDown" => "Page_Down",
        "PrintScreen" => "Print",
        "Home" | "End" | "Insert" | "Delete" | "Pause" => code,
        _ => "",
    };
    let key = if !named.is_empty() {
        named.to_string()
    } else if let Some(key) = code.strip_prefix("Key").or_else(|| code.strip_prefix("Digit")).or(Some(code).filter(|c| c.len() == 1)) {
        key.to_ascii_lowercase()
    } else if let Some(digit) = code.strip_prefix("Numpad").filter(|d| d.len() == 1 && d.as_bytes()[0].is_ascii_digit()) {
        format!("KP_{digit}")
    } else if code.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok()) {
        code.to_string()
    } else {
        return None;
    };
    Some(binding + &key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accelerators_in_gtk_syntax() {
        assert_eq!(gnome_accelerator("Alt+KeyT").as_deref(), Some("<Alt>t"));
        assert_eq!(gnome_accelerator("Control+Alt+Shift+Digit1").as_deref(), Some("<Control><Alt><Shift>1"));
        assert_eq!(gnome_accelerator("Super+Space").as_deref(), Some("<Super>space"));
        assert_eq!(gnome_accelerator("Control+F9").as_deref(), Some("<Control>F9"));
        assert_eq!(gnome_accelerator("Alt+Numpad3").as_deref(), Some("<Alt>KP_3"));
        assert_eq!(gnome_accelerator("Alt+Lang1"), None);
    }

    #[test]
    fn same_combination_in_other_words() {
        assert_eq!(normalized("<Primary><Alt>T"), normalized("<Alt><Control>t"));
        assert_ne!(normalized("<Alt>t"), normalized("<Super>t"));
    }

    #[test]
    fn gvariant_and_shell_text() {
        assert!(parse_list("@as []").is_empty());
        let paths = vec!["/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/custom0/".to_string(), format!("{OWN_PREFIX}selection-translate/")];
        assert_eq!(parse_list(&format!("['{}', '{}']", paths[0], paths[1])), paths);
        assert_eq!(quote("it's"), "'it\\'s'");
        assert_eq!(shell_quote("/usr/bin/langsweet"), "/usr/bin/langsweet");
        assert_eq!(shell_quote("/home/me/My Apps/L.AppImage"), "'/home/me/My Apps/L.AppImage'");
    }
}
