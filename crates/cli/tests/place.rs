//! Every format that comes with Restitcher against every other one: does a design stay where it was on the hoop?
use restitcher_core::{kit, plugin::Plugin};

#[test]
fn a_design_keeps_its_place_from_every_format_to_every_other() {
    let all = [
        Plugin::built_in(|words, input| restitcher_plugin_inkstitch::PLUGIN.answer(words, || Ok(input.into()))).unwrap(),
        Plugin::built_in(|words, input| restitcher_plugin_vemb::PLUGIN.answer(words, || Ok(input.into()))).unwrap(),
        Plugin::built_in(|words, input| restitcher_plugin_zigzag::PLUGIN.answer(words, || Ok(input.into()))).unwrap(),
    ];
    let folder = tempfile::tempdir().unwrap();
    let out = kit::place(&all.iter().collect::<Vec<_>>(), folder.path()).unwrap();
    assert_eq!(out.failed, Vec::<String>::new());
    assert_eq!(out.passed.len(), 3 * 3 * 5);
    // None of these programs has to give the place up.
    assert!(out.passed.iter().all(|p| !p.contains("announced")), "{:?}", out.passed);
}
