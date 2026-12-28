// Shared ViewModel logic for MainActivity, ThorManagerView & RemotePresentation:
// profile rules, Bento cycling, bilingual search index, L1/R1 navigation & telemetry formatters.

use crate::i18n;

pub const NAV_PAGES: &[&str] = &[
    "home", "display", "power", "capture", "sleep", "lights", "system",
];

pub fn nav_step(cur_page: &str, dir: i32) -> &'static str {
    let idx = NAV_PAGES.iter().position(|p| *p == cur_page).unwrap_or(0) as i32;
    let n = NAV_PAGES.len() as i32;
    let next = ((idx + dir) % n + n) % n;
    NAV_PAGES[next as usize]
}

pub fn effective_perf_style(engine_mode: &str, perf_style: &str) -> &'static str {
    if engine_mode == "ayn" || perf_style == "ayn" {
        "ayn"
    } else if perf_style == "both" {
        "both"
    } else {
        "thor"
    }
}

pub fn next_perf_mode(engine_mode: &str, perf_style: &str, cur: &str) -> &'static str {
    match effective_perf_style(engine_mode, perf_style) {
        "ayn" => match cur {
            "standard" => "performance",
            "performance" => "high",
            _ => "standard",
        },
        "both" => match cur {
            "auto" => "cool",
            "cool" => "max",
            "max" => "standard",
            "standard" => "performance",
            "performance" => "high",
            _ => "auto",
        },
        _ => match cur {
            "auto" => "cool",
            "cool" => "max",
            _ => "auto",
        },
    }
}

pub fn next_fan_profile(fan_manual: i32, cur: &str) -> &'static str {
    if fan_manual >= 0 {
        return "off";
    }
    match cur {
        "off" => "quiet",
        "quiet" => "balanced",
        "balanced" => "cool",
        "cool" => "max",
        _ => "off",
    }
}

pub fn next_fps_cap(cur: i32) -> i32 {
    match cur {
        0 => 60,
        60 => 120,
        _ => 0,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn fmt_game_line(
    game: &str,
    fps: f32,
    target_fps: i32,
    hz: i32,
    bound: &str,
    u0: i32,
    u1: i32,
    u2: i32,
    has_util: bool,
    es: bool,
) -> String {
    let util = if has_util {
        if es {
            format!(" · Carga {}%/{}%/{}%", u0, u1, u2)
        } else {
            format!(" · Load {}%/{}%/{}%", u0, u1, u2)
        }
    } else {
        String::new()
    };
    if !game.is_empty() {
        let tgt = if target_fps > 0 { target_fps } else { hz };
        let bstr = if bound.is_empty() {
            String::new()
        } else {
            format!(" · {}", i18n::bound_label(bound, es))
        };
        if es {
            format!("Juego: {} · {:.1}/{} fps · {} Hz{}{}", game, fps, tgt, hz, bstr, util)
        } else {
            format!("Game: {} · {:.1}/{} fps · {} Hz{}{}", game, fps, tgt, hz, bstr, util)
        }
    } else if es {
        format!("Juego: Inactivo ({} Hz){} — abre un juego para medir FPS y Autopilot", hz, util)
    } else {
        format!("Game: Idle ({} Hz){} — launch a game to track FPS & Autopilot", hz, util)
    }
}

pub fn fmt_mem_line(ram_u_mb: i64, ram_t_mb: i64, ram_a_mb: i64, swp_mb: i64, psi: f32, es: bool) -> String {
    if es {
        format!(
            "RAM {:.1} / {:.1} GB usada ({:.1} GB libre) · Swap {} MB · PSI {:.2}%",
            ram_u_mb as f64 / 1024.0,
            ram_t_mb as f64 / 1024.0,
            ram_a_mb as f64 / 1024.0,
            swp_mb,
            psi
        )
    } else {
        format!(
            "RAM {:.1} / {:.1} GB used ({:.1} GB free) · Swap {} MB · PSI {:.2}%",
            ram_u_mb as f64 / 1024.0,
            ram_t_mb as f64 / 1024.0,
            ram_a_mb as f64 / 1024.0,
            swp_mb,
            psi
        )
    }
}

pub fn fmt_net_line(qdisc: &str, io_sched: &str, free_gb: f32, es: bool) -> String {
    if es {
        format!("Cola Wi-Fi: {} · E/S disco: {} · {:.1} GB libres", qdisc, io_sched, free_gb)
    } else {
        format!("Wi-Fi queue: {} · Storage I/O: {} · {:.1} GB free", qdisc, io_sched, free_gb)
    }
}

struct SearchEntry {
    page: &'static str,
    label_en: &'static str,
    label_es: &'static str,
    kw: &'static str,
}

const SEARCH_INDEX: &[SearchEntry] = &[
    SearchEntry {
        page: "perf",
        label_en: "Autopilot / Thermal / Fan / FPS / Core Parking / RAM Boost",
        label_es: "Autopilot / Temperatura / Ventilador / FPS / Núcleos / RAM",
        kw: "autopilot thermal fan fps cpu gpu core park ram ayn perf rendimiento ventilador calor",
    },
    SearchEntry {
        page: "display",
        label_en: "Display / Brightness / Blank / Saturation / 20 Filters / HDR",
        label_es: "Pantalla / Brillo / Apagar pantalla / Saturación / 20 filtros / HDR",
        kw: "display brightness blank saturation filter crt scanline hdr pantalla brillo filtro",
    },
    SearchEntry {
        page: "lights",
        label_en: "Stick Lights / Ambient / Static / Rainbow / Custom RGB / Brightness",
        label_es: "Luces de sticks / Ambiente / Fijo / Arcoíris / Color RGB / Brillo",
        kw: "lights led stick rgb ambient static breath rainbow color luces brillo",
    },
    SearchEntry {
        page: "controls",
        label_en: "Controls / ABXY / Crosshair / AYN Button / Thor Keys / Auto-Blank",
        label_es: "Controles / ABXY / Mira / Botón AYN / Thor Keys / Auto-apagado",
        kw: "controls abxy nintendo xbox crosshair ayn button keys keyboard ime turbo gyro mando controles mira teclado",
    },
    SearchEntry {
        page: "audio",
        label_en: "Audio / Volume / Speaker DSP (ThorDsp) / Bass / Voice / Night / Mono",
        label_es: "Audio / Volumen / ThorDsp / Graves / Voz / Nocturno / Mono",
        kw: "audio volume speaker dsp thordsp bass voice night mono sonido volumen altavoz graves",
    },
    SearchEntry {
        page: "sleep",
        label_en: "Battery Health / Cycles / Sleep / Lid Guard / TRIM / Compile",
        label_es: "Batería / Ciclos / Reposo / Tapa / TRIM / Compilar",
        kw: "battery health cycles charge 80 5v bypass direct power sleep lid trim dexopt bateria carga reposo tapa",
    },
    SearchEntry {
        page: "net",
        label_en: "Wi-Fi Low Latency / TCP / FQ-CoDel / Storage I/O",
        label_es: "Wi-Fi baja latencia / TCP / FQ-CoDel / E/S disco",
        kw: "wifi tcp fq_codel latency network io scheduler almacenamiento red",
    },
    SearchEntry {
        page: "system",
        label_en: "System Theme (Material You) / Backup & Restore / Android Settings",
        label_es: "Tema del sistema / Copia de seguridad / Ajustes de Android",
        kw: "theme material oled blue cyan green purple dark mode backup restore copia restaurar tema ajustes",
    },
    SearchEntry {
        page: "frosty",
        label_en: "Frosty / GMS Freeze / Kernel VM / Window Blurs",
        label_es: "Frosty / Congelar GMS / VM del núcleo / Desenfoques",
        kw: "frosty gms blur vm kernel",
    },
    SearchEntry {
        page: "apps",
        label_en: "Apps Manager / Background Limits / Force Stop",
        label_es: "Gestor de apps / Segundo plano / Detener",
        kw: "apps manager background stop debloat aplicaciones",
    },
    SearchEntry {
        page: "gallery",
        label_en: "Screenshots / Replay Clips / Gallery",
        label_es: "Capturas / Clips / Galería",
        kw: "gallery screenshot clip replay capturas galeria",
    },
    SearchEntry {
        page: "health",
        label_en: "System Health / Repair / Session History / Logs / Crashes",
        label_es: "Estado / Reparar / Historial / Registros / Fallos",
        kw: "health repair history session chart logs crash report informe estado historial registro",
    },
];

/// Returns newline-delimited `page\tlabel` pairs matching `query` (bilingual EN + ES).
pub fn search_pages(query: &str, es: bool) -> String {
    let q = query.trim().to_lowercase();
    let mut out = String::new();
    for e in SEARCH_INDEX {
        let lbl = if es { e.label_es } else { e.label_en };
        if !q.is_empty()
            && !lbl.to_lowercase().contains(&q)
            && !e.kw.contains(&q)
            && !e.page.contains(&q)
        {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(e.page);
        out.push('\t');
        out.push_str(lbl);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_and_bento_cycling() {
        assert_eq!(nav_step("home", 1), "display");
        assert_eq!(nav_step("home", -1), "system");
        assert_eq!(nav_step("system", 1), "home");
        assert_eq!(next_perf_mode("ayn", "thor", "standard"), "performance");
        assert_eq!(next_perf_mode("ayn", "thor", "auto"), "standard");
        assert_eq!(next_perf_mode("thor", "thor", "auto"), "cool");
        assert_eq!(next_perf_mode("thor", "both", "max"), "standard");
        assert_eq!(next_fan_profile(50, "cool"), "off");
        assert_eq!(next_fan_profile(-1, "balanced"), "cool");
        assert_eq!(next_fps_cap(0), 60);
        assert_eq!(next_fps_cap(60), 120);
        assert_eq!(next_fps_cap(120), 0);
    }

    #[test]
    fn search_and_formatters() {
        let es = search_pages("ventilador", true);
        assert!(es.starts_with("perf\t"));
        let bk = search_pages("backup", false);
        assert!(bk.starts_with("system\t"));
        let gl = fmt_game_line("Azahar", 59.8, 60, 120, "GPU", 20, 10, 5, true, true);
        assert!(gl.contains("Juego: Azahar"));
        assert!(gl.contains("Limitado por GPU"));
        assert!(fmt_mem_line(2048, 8192, 6144, 512, 0.25, false).contains("2.0 / 8.0 GB used"));
        assert!(fmt_net_line("fq_codel", "mq-deadline", 41.6, true).contains("41.6 GB libres"));
    }
}
