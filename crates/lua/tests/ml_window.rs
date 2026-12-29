//! An MLWindow's text (`spec/rules/ui-controls.md` §5): `SetAML`'s is a document, whose text is white where it names no
//! colour; `SetText`'s has the window's `TextColor`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use openstar_lua::openstar_ui::{UiFiles, UiResources, WindowTree};
use openstar_lua::LuaRuntime;

struct Files(HashMap<String, String>);

impl UiFiles for Files {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.0.iter().find(|(k, _)| k.eq_ignore_ascii_case(path)).map(|(_, v)| v.as_bytes().to_vec())
    }
    fn list(&self, _dir: &str) -> Vec<String> {
        Vec::new()
    }
}

// The Quest Log's episode summary window.
const FORMS: &str = r#"<Forms>
  <Form Class="MLWindow" Name="Text" TextColor="ff31fcf6" RAnchorOffset="300" BAnchorOffset="40"/>
</Forms>"#;

/// A grid cell takes AML in place of its text, as the guild's news and the circles' members do.
#[test]
fn a_grid_cell_takes_a_document() {
    let mut rt = LuaRuntime::new().unwrap();
    let tree = Rc::new(RefCell::new(WindowTree::new(&["DefaultStratum"])));
    let form = r#"<Forms><Form Class="Grid" Name="G" RAnchorOffset="100" BAnchorOffset="100" RowHeight="20" MultiColumn="1">
        <Column Name="A" Width="50"/><Column Name="B" Width="50"/></Form></Forms>"#;
    let files = Files(HashMap::from([("UI/Test/Test.xml".to_owned(), form.to_owned())]));
    rt.attach_ui(Rc::clone(&tree), Rc::new(RefCell::new(UiResources::empty())), Rc::new(files));
    let cell = || {
        let tree = tree.borrow();
        let cell = tree.get(tree.roots()[0]).unwrap().grid.as_ref().unwrap().rows[0].cells[1].clone();
        let runs = cell.doc.iter().flat_map(|p| &p.runs);
        (cell.text.clone(), runs.map(|r| (r.text.clone(), r.color.clone())).collect::<Vec<_>>())
    };
    let lua = |code: &str| rt.exec("Test", "t.lua", code.as_bytes()).unwrap();
    lua(r#"G = Apollo.LoadForm(XmlDoc.CreateFromFile("UI/Test/Test.xml"), "G", nil, {}) G:AddRow("") G:SetCellText(1, 2, "old")"#);
    lua(r#"G:SetCellDoc(1, 2, '<T TextColor="ff237083">Agent Pheris</T>')"#);
    assert_eq!(cell(), (String::new(), vec![("Agent Pheris".to_owned(), Some("ff237083".to_owned()))]));
    lua(r#"G:SetCellText(1, 2, "new")"#);
    assert_eq!(cell(), ("new".to_owned(), vec![]));
}

#[test]
fn only_set_aml_makes_the_text_a_document() {
    let mut rt = LuaRuntime::new().unwrap();
    let tree = Rc::new(RefCell::new(WindowTree::new(&["DefaultStratum"])));
    let files = Files(HashMap::from([("UI/Test/Test.xml".to_owned(), FORMS.to_owned())]));
    rt.attach_ui(Rc::clone(&tree), Rc::new(RefCell::new(UiResources::empty())), Rc::new(files));
    rt.exec("Test", "t.lua", br#"W = Apollo.LoadForm(XmlDoc.CreateFromFile("UI/Test/Test.xml"), "Text", nil, {})"#)
        .unwrap();
    let state = || {
        let tree = tree.borrow();
        let id = tree.roots()[0];
        let w = tree.get(id).unwrap();
        (w.text.clone(), w.ml_document)
    };
    assert!(!state().1);
    rt.exec("Test", "t.lua", br#"W:SetAML("<P Align=\"Center\">(<T>0</T>/2)</P>")"#).unwrap();
    assert_eq!(state(), ("(0/2)".to_owned(), true));
    // The scripts read no text from it (checked against the real client on 2026-12-29).
    assert_eq!(rt.lua().load("return W:GetText()").eval::<String>().unwrap(), "");
    rt.exec("Test", "t.lua", br#"W:SetText("Arrival")"#).unwrap();
    assert_eq!(state(), ("Arrival".to_owned(), false));
    assert_eq!(rt.lua().load("return W:GetText()").eval::<String>().unwrap(), "Arrival");
}
