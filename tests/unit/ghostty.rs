use super::*;

const GRUVBOX: &str = "palette = 0=#1d2021\npalette = 1=#cc241d\nbackground = #1d2021\n\
    foreground = #ebdbb2\ncursor-color = #ebdbb2\nselection-background = #665c54\n";

#[test]
fn a_configuration_comes_to_its_themes_colours_with_its_own_over_them() {
    let named = |name: &str| (name == "Gruvbox Dark Hard").then(|| GRUVBOX.to_owned());
    let config = "# Mine.\ntheme = Gruvbox Dark Hard\nkeybind = shift+enter=text:\\x1b\\r\n";
    let theme = json!({
        "background": "#1d2021",
        "foreground": "#ebdbb2",
        "cursor": "#ebdbb2",
        "palette": ["0=#1d2021", "1=#cc241d"],
    });
    assert_eq!(read(config, named), Some(theme.clone()));
    // What the configuration sets itself stands, wherever in it the theme is named.
    let own = "background = 000000\npalette = 1=#ff0000\npalette = 9=fb4934\ntheme = \"Gruvbox Dark Hard\"\n";
    let mut over = theme.clone();
    over["background"] = json!("#000000");
    over["palette"] = json!(["0=#1d2021", "1=#ff0000", "9=#fb4934"]);
    assert_eq!(read(own, named), Some(over));
    // Of one for the light and one for the dark, the dark.
    let pair = "theme = light:Day, dark:Gruvbox Dark Hard";
    assert_eq!(read(pair, named), Some(theme.clone()));
    // A colour set to nothing, or by a name, is left to the terminal.
    let unset =
        "theme = Gruvbox Dark Hard\ncursor-color =\nforeground = cell-foreground\npalette = 0=red";
    let mut left = theme;
    left.as_object_mut().unwrap().remove("cursor");
    left.as_object_mut().unwrap().remove("foreground");
    assert_eq!(read(unset, named), Some(left));
    // A theme that is not to be found, and a configuration of no colours.
    assert_eq!(read("theme = Gone", named), None);
    assert_eq!(read("font-size = 13\n# background = #000000\n", named), None);
}

#[test]
fn a_configuration_names_the_fonts_of_its_text() {
    let two = "font-family = Fira Code\nfont-size = 13\nfont-family = \"Noto Sans Mono\"\n";
    assert_eq!(families(two), ["Fira Code", "Noto Sans Mono"]);
    // One named as nothing begins the list again.
    assert_eq!(families("font-family = One\nfont-family = \"\"\nfont-family = Two"), ["Two"]);
    // The fonts of one look alone, and a configuration of none, name nothing.
    assert!(families("font-family-bold = Heavy\n# font-family = Gone\ntheme = Day").is_empty());
}

#[test]
fn the_theme_follows_the_configuration_as_it_is_saved() {
    let home = std::env::temp_dir().join(format!("rexy-ghostty-theme-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    let (own, elsewhere) = (home.join("ghostty"), home.join("elsewhere"));
    fs::create_dir_all(own.join("themes")).unwrap();
    fs::create_dir_all(&elsewhere).unwrap();
    let (file, config) = (own.join("themes/Mine"), own.join("config"));
    fs::write(&file, "background = #111111\n").unwrap();
    fs::write(&config, "theme = Mine\n").unwrap();
    let mut theme = follow(home.clone());
    let background = |color: &str| Some(json!({ "background": color }));
    assert_eq!(*theme.borrow_and_update(), background("#111111"));
    let mut next = || {
        let began = std::time::Instant::now();
        while !theme.has_changed().unwrap() {
            assert!(began.elapsed() < Duration::from_secs(5), "the theme did not change");
            thread::sleep(Duration::from_millis(10));
        }
        theme.borrow_and_update().clone()
    };
    // The theme's own file, written where it is.
    fs::write(&file, "background = #222222\n").unwrap();
    assert_eq!(next(), background("#222222"));
    // The configuration, saved by putting another file in its place.
    fs::write(own.join("config.new"), "background = #333333\n").unwrap();
    fs::rename(own.join("config.new"), &config).unwrap();
    assert_eq!(next(), background("#333333"));
    // The newer name, which was not there to begin with.
    fs::write(own.join("config.ghostty"), "background = #444444\n").unwrap();
    assert_eq!(next(), background("#444444"));
    // A link to a file kept elsewhere, and that file written where it is kept.
    fs::remove_file(own.join("config.ghostty")).unwrap();
    assert_eq!(next(), background("#333333"));
    fs::write(elsewhere.join("config"), "background = #555555\n").unwrap();
    fs::remove_file(&config).unwrap();
    std::os::unix::fs::symlink(elsewhere.join("config"), &config).unwrap();
    assert_eq!(next(), background("#555555"));
    fs::write(elsewhere.join("config"), "background = #666666\n").unwrap();
    assert_eq!(next(), background("#666666"));
    // Colours that go are not followed: the last are kept.
    fs::write(elsewhere.join("config"), "# None.\n").unwrap();
    thread::sleep(SETTLE * 3);
    assert!(!theme.has_changed().unwrap());
    assert_eq!(*theme.borrow(), background("#666666"));
    // With no one to tell, the next change ends the following.
    drop(theme);
    fs::remove_dir_all(&home).unwrap();
}

#[test]
fn a_theme_with_nowhere_to_hear_of_is_read_once() {
    let home = std::env::temp_dir().join(format!("rexy-ghostty-none-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    assert_eq!(*follow(home).borrow(), None);
}

#[test]
fn the_configuration_is_in_either_file_and_the_newer_name_stands_over_the_older() {
    let home = std::env::temp_dir().join(format!("rexy-ghostty-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    fs::create_dir_all(home.join("ghostty")).unwrap();
    let (old, new) = (home.join("ghostty/config"), home.join("ghostty/config.ghostty"));
    // Neither.
    assert_eq!(read_config(&home), None);
    // The new name alone, as Ghostty writes it now.
    fs::write(&new, "theme = Gruvbox Dark Hard\n").unwrap();
    assert!(read_config(&home).unwrap().contains("theme = Gruvbox Dark Hard"));
    // Both: the old is read first, so that the new one's colours stand.
    fs::write(&old, "background = #111111\nfont-family = Old").unwrap();
    fs::write(&new, "background = #222222\nfont-family = New").unwrap();
    let both = read_config(&home).unwrap();
    assert_eq!(families(&both), ["Old", "New"]);
    assert_eq!(read(&both, |_| None), Some(json!({ "background": "#222222" })));
    // The old name alone.
    fs::remove_file(&new).unwrap();
    assert_eq!(families(&read_config(&home).unwrap()), ["Old"]);
    fs::remove_dir_all(&home).unwrap();
}

fn temp_dir(tag: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rexy-ghostty-{tag}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn config_file_includes_expand_omarchy_themes_and_cjk_fallback_without_cycles() {
    let root = temp_dir("includes");
    let user_home = root.join("home");
    let config_home = user_home.join(".config");
    let ghostty_dir = config_home.join("ghostty");
    let theme_dir = user_home.join(".local/state/omarchy/current/theme");
    fs::create_dir_all(&ghostty_dir).unwrap();
    fs::create_dir_all(&theme_dir).unwrap();

    fs::write(
        theme_dir.join("ghostty.conf"),
        "background = #282828\nforeground = #d4be98\ncursor-color = #d4be98\npalette = 0=#282828\npalette = 1=#ea6962\n",
    )
    .unwrap();
    fs::write(ghostty_dir.join("cjk-fallback"), "font-family = \"matsunoha-tc-1.0\"\n").unwrap();
    // Self-referential cycle should be ignored cleanly.
    fs::write(ghostty_dir.join("cycle.conf"), "config-file = ?cycle.conf\npalette = 2=#a9b665\n")
        .unwrap();
    fs::write(
        ghostty_dir.join("config"),
        concat!(
            "config-file = ?\"~/.local/state/omarchy/current/theme/ghostty.conf\"\n",
            "config-file = \"?~/.config/ghostty/missing.conf\"\n",
            "config-file = ?cycle.conf\n",
            "font-family = \"Monaspace Neon NF\"\n",
            "foreground = #ebdbb2\n",
            "config-file = ?cjk-fallback\n",
        ),
    )
    .unwrap();

    // Ghostty loads `config-file` includes after the file that names them, so
    // `ghostty.conf`'s foreground overrides `config`'s even though it is listed first.
    let expanded = read_config_in(&config_home, Some(&user_home)).unwrap();
    assert_eq!(families(&expanded), ["Monaspace Neon NF", "matsunoha-tc-1.0"]);
    assert_eq!(
        read(&expanded, |_| None),
        Some(json!({
            "background": "#282828",
            "foreground": "#d4be98",
            "cursor": "#d4be98",
            "palette": ["0=#282828", "1=#ea6962", "2=#a9b665"],
        }))
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn included_theme_follows_omarchy_atomic_directory_swap() {
    let root = temp_dir("omarchy-swap");
    let user_home = root.join("home");
    let config_home = user_home.join(".config");
    let ghostty_dir = config_home.join("ghostty");
    let current_dir = user_home.join(".local/state/omarchy/current");
    let theme_dir = current_dir.join("theme");
    let next_dir = current_dir.join("next-theme");
    let old_dir = current_dir.join("old-theme");
    fs::create_dir_all(&ghostty_dir).unwrap();
    fs::create_dir_all(&theme_dir).unwrap();

    fs::write(theme_dir.join("ghostty.conf"), "background = #282828\n").unwrap();
    fs::write(
        ghostty_dir.join("config"),
        "config-file = ?\"~/.local/state/omarchy/current/theme/ghostty.conf\"\n",
    )
    .unwrap();

    let mut theme = follow_in(config_home, Some(user_home));
    let background = |color: &str| Some(json!({ "background": color }));
    assert_eq!(*theme.borrow_and_update(), background("#282828"));

    let mut next = || {
        let began = std::time::Instant::now();
        while !theme.has_changed().unwrap() {
            assert!(began.elapsed() < Duration::from_secs(5), "the theme did not change");
            thread::sleep(Duration::from_millis(10));
        }
        theme.borrow_and_update().clone()
    };

    // Simulate `omarchy-theme-set`: stage `next-theme` and swap it into `theme`.
    fs::create_dir_all(&next_dir).unwrap();
    fs::write(next_dir.join("ghostty.conf"), "background = #1a1b26\n").unwrap();
    fs::rename(&theme_dir, &old_dir).unwrap();
    fs::rename(&next_dir, &theme_dir).unwrap();
    fs::remove_dir_all(&old_dir).unwrap();
    assert_eq!(next(), background("#1a1b26"));

    // Verify watches re-armed onto the newly swapped `theme` directory.
    fs::write(theme_dir.join("ghostty.conf"), "background = #eff1f5\n").unwrap();
    assert_eq!(next(), background("#eff1f5"));

    drop(theme);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn config_file_values_parse_quotes_optional_tilde_and_reset() {
    let base = Path::new("/base/dir");
    let user = Path::new("/users/alice");
    let text = concat!(
        "# config-file = ignored.conf\n",
        "config-file = ?\"~/a.conf\"   \n",
        "config-file = \"?b.conf\"\n",
        "config-file = ?c.conf\n",
        "config-file = \"d with spaces.conf\"\n",
        "config-file = e.conf\n",
        "config-file = ~\n",
        "config-file = \"unmatched\n",
        "config-file = ?\"\"\n",
        "config-file = ?\n",
        "config-file =\n",
        "config-file = \"\"\n",
    );
    let items: Vec<_> = config_files(text, base, Some(user)).collect();
    assert_eq!(items.len(), 9);
    let paths: Vec<_> = items
        .iter()
        .map(|item| match item {
            Include::Reset => None,
            Include::Path { path, .. } => Some(path.clone()),
        })
        .collect();
    assert_eq!(
        paths,
        vec![
            Some(PathBuf::from("/users/alice/a.conf")),
            Some(PathBuf::from("/base/dir/b.conf")),
            Some(PathBuf::from("/base/dir/c.conf")),
            Some(PathBuf::from("/base/dir/d with spaces.conf")),
            Some(PathBuf::from("/base/dir/e.conf")),
            Some(PathBuf::from("/users/alice")),
            Some(PathBuf::from("/base/dir/\"unmatched")),
            None,
            None,
        ]
    );
}

#[test]
fn config_files_load_in_ghostty_order_with_dedupe_cycles_and_resets() {
    // Both top-level files load before config's includes.
    let home = temp_dir("order");
    let own = home.join("ghostty");
    fs::create_dir_all(&own).unwrap();
    fs::write(own.join("c.conf"), "background = #111111\n").unwrap();
    fs::write(own.join("config"), "config-file = \"c.conf\"\n").unwrap();
    fs::write(own.join("config.ghostty"), "background = #999999\n").unwrap();
    let loaded = load_config_in(&home, None).unwrap();
    assert_eq!(read(&loaded.text, |_| None), Some(json!({ "background": "#111111" })));

    // Empty config-file in config.ghostty clears config's queued includes.
    fs::write(own.join("config.ghostty"), "config-file =\nbackground = #445566\n").unwrap();
    let loaded = load_config_in(&home, None).unwrap();
    assert_eq!(read(&loaded.text, |_| None), Some(json!({ "background": "#445566" })));

    // Global canonical dedupe: [c, b] with b -> c skips the second c.
    fs::remove_file(own.join("config.ghostty")).unwrap();
    fs::write(own.join("c.conf"), "background = #111111\n").unwrap();
    fs::write(own.join("b.conf"), "background = #222222\nconfig-file = \"c.conf\"\n").unwrap();
    fs::write(own.join("config"), "config-file = \"c.conf\"\nconfig-file = \"b.conf\"\n").unwrap();
    let loaded = load_config_in(&home, None).unwrap();
    assert_eq!(read(&loaded.text, |_| None), Some(json!({ "background": "#222222" })));

    // Clear by index: config -> [a, b], a clears and appends [d, e] -> d skipped, e loaded.
    fs::write(own.join("d.conf"), "background = #dddddd\nforeground = #111111\n").unwrap();
    fs::write(own.join("e.conf"), "background = #eeeeee\n").unwrap();
    fs::write(
        own.join("a.conf"),
        "config-file =\nconfig-file = \"d.conf\"\nconfig-file = \"e.conf\"\n",
    )
    .unwrap();
    fs::write(own.join("b.conf"), "background = #bbbbbb\n").unwrap();
    fs::write(own.join("config"), "config-file = \"a.conf\"\nconfig-file = \"b.conf\"\n").unwrap();
    let loaded = load_config_in(&home, None).unwrap();
    assert_eq!(read(&loaded.text, |_| None), Some(json!({ "background": "#eeeeee" })));

    // Cycles terminate cleanly.
    fs::write(own.join("a.conf"), "background = #aaaaaa\nconfig-file = \"b.conf\"\n").unwrap();
    fs::write(own.join("b.conf"), "background = #bbbbbb\nconfig-file = \"a.conf\"\n").unwrap();
    fs::write(own.join("config"), "config-file = \"a.conf\"\n").unwrap();
    let loaded = load_config_in(&home, None).unwrap();
    assert_eq!(read(&loaded.text, |_| None), Some(json!({ "background": "#bbbbbb" })));

    // MAX_CONFIG_FILES cap holds on long chains.
    let chain = temp_dir("cap");
    let chain_own = chain.join("ghostty");
    fs::create_dir_all(&chain_own).unwrap();
    for i in 0..80 {
        let content = format!("background = #{i:06x}\nconfig-file = \"f{}.conf\"\n", i + 1);
        fs::write(chain_own.join(format!("f{i}.conf")), content).unwrap();
    }
    fs::write(chain_own.join("config"), "config-file = \"f0.conf\"\n").unwrap();
    let loaded = load_config_in(&chain, None).unwrap();
    // config (1) + f0..f62 (63) = 64 files loaded; f63 and beyond are not read.
    assert!(loaded.text.contains("00003e"));
    assert!(!loaded.text.contains("00003f"));

    fs::remove_dir_all(&home).unwrap();
    fs::remove_dir_all(&chain).unwrap();
}

#[test]
fn relative_config_files_follow_ghostty_symlink_rules() {
    let root = temp_dir("symlink-rel");
    let own = root.join("ghostty");
    let real = root.join("real");
    fs::create_dir_all(&own).unwrap();
    fs::create_dir_all(&real).unwrap();

    // Symlinked top-level config resolves relative includes against the opened dir (ghostty/).
    fs::write(own.join("top_rel.conf"), "background = #111111\n").unwrap();
    fs::write(real.join("top_rel.conf"), "background = #222222\n").unwrap();
    fs::write(real.join("top_target.conf"), "config-file = \"top_rel.conf\"\n").unwrap();
    std::os::unix::fs::symlink(real.join("top_target.conf"), own.join("config")).unwrap();
    let loaded = load_config_in(&root, None).unwrap();
    assert_eq!(read(&loaded.text, |_| None), Some(json!({ "background": "#111111" })));

    // Symlinked included file (relative include) resolves nested relative includes against its target dir (real/).
    fs::remove_file(own.join("config")).unwrap();
    fs::write(own.join("inc_rel.conf"), "background = #333333\n").unwrap();
    fs::write(real.join("inc_rel.conf"), "background = #444444\n").unwrap();
    fs::write(real.join("inc_target.conf"), "config-file = \"inc_rel.conf\"\n").unwrap();
    std::os::unix::fs::symlink(real.join("inc_target.conf"), own.join("link.conf")).unwrap();
    fs::write(own.join("config"), "config-file = \"link.conf\"\n").unwrap();
    let loaded = load_config_in(&root, None).unwrap();
    assert_eq!(read(&loaded.text, |_| None), Some(json!({ "background": "#444444" })));

    // Symlinked included file (absolute or ~/ include) resolves nested relative includes against its written dir (ghostty/).
    fs::write(
        own.join("config"),
        format!("config-file = \"{}\"\n", own.join("link.conf").display()),
    )
    .unwrap();
    let loaded = load_config_in(&root, None).unwrap();
    assert_eq!(read(&loaded.text, |_| None), Some(json!({ "background": "#333333" })));

    fs::write(own.join("config"), "config-file = \"~/ghostty/link.conf\"\n").unwrap();
    let loaded = load_config_in(&root, Some(&root)).unwrap();
    assert_eq!(read(&loaded.text, |_| None), Some(json!({ "background": "#333333" })));

    // Two distinct absolute symlinks to the same file each resolve nested relative includes
    // against their own directory without canonical deduplication skipping the second.
    let dir_a = root.join("dir_a");
    let dir_b = root.join("dir_b");
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();
    fs::write(dir_a.join("child.conf"), "background = #101010\nforeground = #aaaaaa\n").unwrap();
    fs::write(dir_b.join("child.conf"), "background = #202020\n").unwrap();
    fs::write(real.join("shared.conf"), "config-file = \"child.conf\"\n").unwrap();
    std::os::unix::fs::symlink(real.join("shared.conf"), dir_a.join("link.conf")).unwrap();
    std::os::unix::fs::symlink(real.join("shared.conf"), dir_b.join("link.conf")).unwrap();
    fs::write(
        own.join("config"),
        format!(
            "config-file = \"{}\"\nconfig-file = \"{}\"\n",
            dir_a.join("link.conf").display(),
            dir_b.join("link.conf").display(),
        ),
    )
    .unwrap();
    let loaded = load_config_in(&root, None).unwrap();
    assert_eq!(
        read(&loaded.text, |_| None),
        Some(json!({ "background": "#202020", "foreground": "#aaaaaa" }))
    );

    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn missing_optional_includes_and_special_files_are_safe() {
    let root = temp_dir("special");
    let own = root.join("ghostty");
    fs::create_dir_all(own.join("adir")).unwrap();
    let fifo = own.join("pipe.conf");
    let c_fifo = CString::new(fifo.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) }, 0);

    let missing_opt = root.join("missing/opt.conf");
    fs::write(
        own.join("config"),
        format!(
            "background = #123456\n\
             config-file = ?\"{}\"\n\
             config-file = \"missing.conf\"\n\
             config-file = \"adir\"\n\
             config-file = \"pipe.conf\"\n",
            missing_opt.display()
        ),
    )
    .unwrap();
    let loaded = load_config_in(&root, None).unwrap();
    assert_eq!(read(&loaded.text, |_| None), Some(json!({ "background": "#123456" })));
    assert!(loaded.referenced.contains(&missing_opt));

    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn nested_config_chain_applies_theme_fonts_and_watches() {
    let user = temp_dir("nested");
    let xdg = user.join(".config");
    let own = xdg.join("ghostty");
    let dotfiles = user.join("dotfiles/ghostty");
    let current = user.join(".local/state/themes/current");
    let theme_dir = current.join("active");
    fs::create_dir_all(own.join("themes")).unwrap();
    fs::create_dir_all(dotfiles.join("themes")).unwrap();
    fs::create_dir_all(&theme_dir).unwrap();

    fs::write(
        dotfiles.join("themes/base-dark"),
        "background = #17191B\nforeground = #D2D0CB\ncursor-color = #9EA4AC\npalette = 0=#1F2326\n",
    )
    .unwrap();
    std::os::unix::fs::symlink(dotfiles.join("themes/base-dark"), own.join("themes/base-dark"))
        .unwrap();

    fs::write(
        dotfiles.join("config"),
        "font-family = \"Mono Base\"\n\
         theme = base-dark\n\
         cursor-color = cell-foreground\n\
         config-file = ?\"~/.config/ghostty/other.conf\"\n\
         config-file = ?\"~/.config/ghostty/platform.conf\"\n",
    )
    .unwrap();
    fs::write(
        dotfiles.join("platform.conf"),
        "config-file = ?\"~/.local/state/themes/current/active/ghostty.conf\"\n\
         font-family = \"\"\n\
         font-family = \"Mono Override\"\n",
    )
    .unwrap();
    std::os::unix::fs::symlink(dotfiles.join("config"), own.join("config")).unwrap();
    std::os::unix::fs::symlink(dotfiles.join("platform.conf"), own.join("platform.conf")).unwrap();

    fs::write(
        theme_dir.join("ghostty.conf"),
        "background = #f4f1ea\nforeground = #2a2d31\ncursor-color = #2a2d31\npalette = 0=#f4f1ea\n",
    )
    .unwrap();

    let loaded = load_config_in(&xdg, Some(&user)).unwrap();
    let named =
        |name: &str| theme_candidates(&xdg, name).into_iter().find_map(|p| read_regular(&p));
    assert_eq!(
        read(&loaded.text, named),
        Some(json!({
            "background": "#f4f1ea",
            "foreground": "#2a2d31",
            "cursor": "#2a2d31",
            "palette": ["0=#f4f1ea"],
        }))
    );
    assert_eq!(families(&loaded.text), ["Mono Override"]);

    let watched = kept_in(&xdg, Some(&user));
    assert!(watched.contains(&own));
    assert!(watched.contains(&dotfiles));
    assert!(watched.contains(&dotfiles.join("themes")));
    assert!(watched.contains(&theme_dir));
    assert!(watched.contains(&current));
    for forbidden in [Path::new("/"), Path::new("/home"), Path::new("/tmp"), &user, &xdg] {
        assert!(!watched.contains(&forbidden.to_path_buf()), "must not watch {forbidden:?}");
    }

    fs::remove_dir_all(&user).unwrap();
}

#[test]
fn reset_after_many_optional_includes_still_watches_active_include() {
    let root = temp_dir("reset-watch");
    let own = root.join("ghostty");
    let active_dir = root.join("active");
    fs::create_dir_all(&own).unwrap();
    fs::create_dir_all(&active_dir).unwrap();
    let active_file = active_dir.join("theme.conf");
    fs::write(&active_file, "background = #112233\n").unwrap();

    let mut config = String::new();
    for i in 0..300 {
        config.push_str(&format!("config-file = ?\"missing-{i}.conf\"\n"));
    }
    config.push_str(&format!("config-file =\nconfig-file = ?\"{}\"\n", active_file.display()));
    fs::write(own.join("config"), config).unwrap();

    let loaded = load_config_in(&root, None).unwrap();
    assert_eq!(read(&loaded.text, |_| None), Some(json!({ "background": "#112233" })));
    assert!(kept_in(&root, None).contains(&active_dir));

    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn named_themes_never_load_from_working_directory() {
    let home = temp_dir("theme-cwd");
    let own = home.join("ghostty/themes");
    fs::create_dir_all(&own).unwrap();
    let abs = home.join("external-theme");
    fs::write(&abs, "background = #abcdef\n").unwrap();
    fs::write(own.join("Mine"), "background = #112233\n").unwrap();

    // Cargo.toml exists in the repo's working directory; a relative name must not resolve there.
    let resolve = |name: &str| theme_candidates(&home, name).into_iter().find(|p| p.is_file());
    assert_eq!(resolve("Cargo.toml"), None);
    assert_eq!(resolve("Mine"), Some(own.join("Mine")));
    assert_eq!(resolve(abs.to_str().unwrap()), Some(abs.clone()));

    // Empty or relative XDG_DATA_DIRS entries must not produce relative candidates.
    let candidates =
        theme_candidates_in(&home, "Mine", std::ffi::OsStr::new(":./rel:rel:/usr/share"));
    assert!(candidates.iter().all(|p| p.is_absolute()));
    assert!(candidates.contains(&PathBuf::from("/usr/share/ghostty/themes/Mine")));

    fs::remove_dir_all(&home).unwrap();
}

#[test]
fn external_absolute_theme_recovers_after_deletion() {
    let root = temp_dir("external-theme");
    let own = root.join("ghostty");
    let ext = root.join("external/themes");
    fs::create_dir_all(&own).unwrap();
    fs::create_dir_all(&ext).unwrap();
    let theme_file = ext.join("custom");
    fs::write(&theme_file, "background = #111111\n").unwrap();
    fs::write(own.join("config"), format!("theme = {}\n", theme_file.display())).unwrap();

    let mut theme = follow_in(root.clone(), None);
    assert_eq!(*theme.borrow_and_update(), Some(json!({ "background": "#111111" })));

    // Remove the external theme file and let the watcher settle for > SETTLE.
    fs::remove_file(&theme_file).unwrap();
    thread::sleep(SETTLE * 2);
    assert!(kept_in(&root, None).contains(&ext));

    // Recreating it must trigger a reload.
    fs::write(&theme_file, "background = #445566\n").unwrap();
    let began = Instant::now();
    while !theme.has_changed().unwrap() {
        assert!(began.elapsed() < Duration::from_secs(5), "external theme did not recover");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(*theme.borrow_and_update(), Some(json!({ "background": "#445566" })));

    drop(theme);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_theme_follows_included_files_and_atomic_directory_swaps() {
    let root = temp_dir("swap");
    let own = root.join("ghostty");
    let current = root.join("state/current");
    let theme_dir = current.join("theme");
    let next_dir = current.join("next-theme");
    fs::create_dir_all(own.join("themes")).unwrap();
    fs::create_dir_all(&theme_dir).unwrap();

    fs::write(own.join("themes/Base"), "background = #17191b\n").unwrap();
    let theme_file = theme_dir.join("ghostty.conf");
    fs::write(&theme_file, "background = #17191b\n").unwrap();
    let overlay = own.join("overlay.conf");
    fs::write(&overlay, format!("config-file = ?\"{}\"\n", theme_file.display())).unwrap();
    fs::write(own.join("config"), "theme = Base\nconfig-file = ?\"overlay.conf\"\n").unwrap();

    let mut theme = follow_in(root.clone(), None);
    let bg = |c: &str| Some(json!({ "background": c }));
    assert_eq!(*theme.borrow_and_update(), bg("#17191b"));

    let next = |theme: &mut Theme| {
        let began = Instant::now();
        while !theme.has_changed().unwrap() {
            assert!(began.elapsed() < Duration::from_secs(5), "the theme did not change");
            thread::sleep(Duration::from_millis(10));
        }
        theme.borrow_and_update().clone()
    };

    // First swap: rm -rf theme && mv next-theme theme with many files inside.
    fs::create_dir_all(&next_dir).unwrap();
    for i in 0..25 {
        fs::write(theme_dir.join(format!("extra-{i}.conf")), "x").unwrap();
        fs::write(next_dir.join(format!("extra-{i}.conf")), "y").unwrap();
    }
    fs::write(next_dir.join("ghostty.conf"), "background = #f4f1ea\n").unwrap();
    fs::remove_dir_all(&theme_dir).unwrap();
    fs::rename(&next_dir, &theme_dir).unwrap();
    assert_eq!(next(&mut theme), bg("#f4f1ea"));

    // Second swap with a deletion gap longer than SETTLE, back to dark.
    fs::create_dir_all(&next_dir).unwrap();
    fs::write(next_dir.join("ghostty.conf"), "background = #101214\n").unwrap();
    fs::remove_dir_all(&theme_dir).unwrap();
    thread::sleep(SETTLE + Duration::from_millis(120));
    fs::rename(&next_dir, &theme_dir).unwrap();
    let began = Instant::now();
    loop {
        if *theme.borrow_and_update() == bg("#101214") {
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(5), "second swap did not arrive");
        thread::sleep(Duration::from_millis(20));
    }

    // Symlink retargeting of an included directory is followed too.
    let target_a = root.join("linked/a");
    let target_b = root.join("linked/b");
    fs::create_dir_all(&target_a).unwrap();
    fs::create_dir_all(&target_b).unwrap();
    fs::write(target_a.join("ghostty.conf"), "background = #202020\n").unwrap();
    fs::write(target_b.join("ghostty.conf"), "background = #e0e0e0\n").unwrap();
    let link_dir = root.join("linked/active");
    std::os::unix::fs::symlink(&target_a, &link_dir).unwrap();
    fs::write(
        &overlay,
        format!("config-file = ?\"{}\"\n", link_dir.join("ghostty.conf").display()),
    )
    .unwrap();
    assert_eq!(next(&mut theme), bg("#202020"));
    let link_tmp = root.join("linked/active.new");
    std::os::unix::fs::symlink(&target_b, &link_tmp).unwrap();
    fs::rename(&link_tmp, &link_dir).unwrap();
    assert_eq!(next(&mut theme), bg("#e0e0e0"));

    // Missing optional include created later is picked up automatically.
    let later = root.join("extra/later.conf");
    fs::create_dir_all(root.join("extra")).unwrap();
    fs::write(
        &overlay,
        format!(
            "config-file = ?\"{}\"\nconfig-file = ?\"{}\"\n",
            link_dir.join("ghostty.conf").display(),
            later.display()
        ),
    )
    .unwrap();
    thread::sleep(SETTLE * 2);
    fs::write(&later, "background = #fafafa\n").unwrap();
    assert_eq!(next(&mut theme), bg("#fafafa"));

    drop(theme);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn dangling_symlink_retains_target_directory_watch() {
    let root = temp_dir("dangling-symlink");
    let own = root.join("ghostty");
    let real = root.join("dotfiles");
    fs::create_dir_all(&own).unwrap();
    fs::create_dir_all(&real).unwrap();

    let target = real.join("config");
    fs::write(&target, "background = #111111\n").unwrap();
    std::os::unix::fs::symlink(&target, own.join("config")).unwrap();

    let mut theme = follow_in(root.clone(), None);
    assert_eq!(*theme.borrow_and_update(), Some(json!({ "background": "#111111" })));

    // Unlink target and let the watcher settle while the symlink is dangling.
    fs::remove_file(&target).unwrap();
    thread::sleep(SETTLE * 2);
    assert!(kept_in(&root, None).contains(&real));

    // Recreating the target must still wake the watcher and publish the new theme.
    fs::write(&target, "background = #778899\n").unwrap();
    let began = Instant::now();
    while !theme.has_changed().unwrap() {
        assert!(began.elapsed() < Duration::from_secs(5), "dangling symlink did not recover");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(*theme.borrow_and_update(), Some(json!({ "background": "#778899" })));

    drop(theme);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn debounce_coalesces_multi_step_swap_without_fallback_flash() {
    let root = temp_dir("debounce-swap");
    let own = root.join("ghostty");
    let current = root.join("state/current");
    let theme_dir = current.join("theme");
    let next_dir = current.join("next-theme");
    fs::create_dir_all(own.join("themes")).unwrap();
    fs::create_dir_all(&theme_dir).unwrap();

    fs::write(own.join("themes/Base"), "background = #17191b\n").unwrap();
    let theme_file = theme_dir.join("ghostty.conf");
    fs::write(&theme_file, "background = #222222\n").unwrap();
    fs::write(
        own.join("config"),
        format!("theme = Base\nconfig-file = ?\"{}\"\n", theme_file.display()),
    )
    .unwrap();

    let (sender, mut receiver) = watch::channel(None);
    let mut heard = Heard::new().unwrap();
    assert!(arm_in(&mut heard, &root, None));
    publish_in(&root, None, &sender);
    assert_eq!(*receiver.borrow_and_update(), Some(json!({ "background": "#222222" })));

    fs::create_dir_all(&next_dir).unwrap();
    fs::write(next_dir.join("ghostty.conf"), "background = #f4f1ea\n").unwrap();
    // Drain setup events.
    assert!(heard.wait());

    // Start waiting BEFORE the swap begins, and publish immediately inside the
    // waiter thread when wait() returns. Stretch the swap across multiple events
    // separated by SETTLE/2 (total > SETTLE): without debounce-until-quiet,
    // wait() would return mid-swap while theme_dir is absent and publish Base
    // instead of #f4f1ea.
    let waiter = {
        let root = root.clone();
        thread::spawn(move || {
            let ok = heard.wait();
            if ok {
                arm_in(&mut heard, &root, None);
                publish_in(&root, None, &sender);
            }
            (ok, sender)
        })
    };
    thread::sleep(Duration::from_millis(30));
    fs::remove_dir_all(&theme_dir).unwrap();
    thread::sleep(SETTLE / 2);
    fs::write(current.join("theme.generation"), "gen-2\n").unwrap();
    thread::sleep(SETTLE / 2);
    fs::rename(&next_dir, &theme_dir).unwrap();

    let (ok, _sender) = waiter.join().unwrap();
    assert!(ok);
    assert!(receiver.has_changed().unwrap());
    assert_eq!(*receiver.borrow_and_update(), Some(json!({ "background": "#f4f1ea" })));

    fs::remove_dir_all(&root).unwrap();
}
