//! The Explorer's "Add to Reliure" and "Read in Reliure": verbs of the EPUB and PDF files,
//! written in the user's part of the registry (no administrator needed) at each start, so
//! they follow the program if it moves and the language of the interface. On Windows 11
//! they are under "Show more options".

use windows_registry::CURRENT_USER;

/// Writes the verbs on a thread of its own: a failure is only logged.
pub fn register(language: &str) {
    let (add, read) = super::entry_names(language);
    std::thread::spawn(move || {
        if let Err(error) = write_verbs(&add, &read) {
            log::warn!("cannot add Reliure to the Explorer's menu: {error:#}");
        }
    });
}

fn write_verbs(add: &str, read: &str) -> anyhow::Result<()> {
    let exe = std::env::current_exe()?;
    let exe = exe.to_string_lossy();
    let verbs = [
        ("epub", "Reliure.Add", add, "add"),
        ("pdf", "Reliure.Add", add, "add"),
        ("epub", "Reliure.Read", read, "viewer"),
    ];
    for (extension, verb, name, command) in verbs {
        let key = CURRENT_USER.create(format!(
            r"Software\Classes\SystemFileAssociations\.{extension}\shell\{verb}"
        ))?;
        key.set_string("MUIVerb", name)?;
        key.set_string("Icon", format!("\"{exe}\",0"))?;
        key.create("command")?
            .set_string("", format!("\"{exe}\" {command} \"%1\""))?;
    }
    Ok(())
}
