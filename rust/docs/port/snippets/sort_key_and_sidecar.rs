// Référence du port (compilée, clé de tri et bac à sable testés) : crates mlua 0.12 (luau, send), unicode-normalization 0.1.
use std::time::{Duration, Instant};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Case- and accent-insensitive sort key ("Émile" → "emile", "Œuvre" → "oeuvre").
pub fn sort_key(name: &str) -> String {
    let mut key = String::with_capacity(name.len());
    for c in name.nfd().filter(|c| !is_combining_mark(*c)) {
        for c in c.to_lowercase() {
            match c {
                'œ' => key.push_str("oe"),
                'æ' => key.push_str("ae"),
                'ß' => key.push_str("ss"),
                _ => key.push(c),
            }
        }
    }
    key
}

/// Evaluates a KOReader sidecar as pure data.
pub fn eval_sidecar<T>(
    source: &str,
    limit: Duration,
    read: impl FnOnce(&mlua::Table) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let lua = mlua::Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default())?;
    let started = Instant::now();
    lua.set_interrupt(move |_| {
        if started.elapsed() > limit {
            Err(mlua::Error::runtime("sidecar too slow"))
        } else {
            Ok(mlua::VmState::Continue)
        }
    });
    let env = lua.create_table()?;
    let t: mlua::Table = lua
        .load(source)
        .set_name("sidecar")
        .set_mode(mlua::chunk::ChunkMode::Text)
        .set_environment(env)
        .eval()?;
    read(&t)
}
