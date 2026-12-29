//! Window methods the stock addons call that were once no-ops: an edit box's links, a grid's rows by data and its scrolling,
//! an MLWindow's writing out and the clicks on its text, `IconButton`, and an amount as markup. And with them the way an item
//! goes from a loot line of the chat to a click on it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use openstar_lua::chat::{ChatChannelRow, ChatSystemLib};
use openstar_lua::item::{Item2Row, ItemData, ItemLib};
use openstar_lua::openstar_ui::{MouseButton, UiFiles, UiResources, WindowId, WindowTree};
use openstar_lua::unit::Units;
use openstar_lua::{CurrencyData, CurrencyRow, LuaRuntime, MoneyLib};
use openstar_rules::formula::Formulas;
use openstar_wire::{AnyMessage, ItemAdd, ItemLocation, ItemRecord};

struct Files(HashMap<String, String>);

impl UiFiles for Files {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.0.iter().find(|(k, _)| k.eq_ignore_ascii_case(path)).map(|(_, v)| v.as_bytes().to_vec())
    }
    fn list(&self, _dir: &str) -> Vec<String> {
        Vec::new()
    }
}

const FORMS: &str = r#"<Forms>
  <Form Class="Window" Name="Main" RAnchorOffset="400" BAnchorOffset="300">
    <Control Class="EditBox" Name="Input" RAnchorOffset="200" BAnchorOffset="20"/>
    <Control Class="Grid" Name="Grid" TAnchorOffset="20" RAnchorOffset="200" BAnchorOffset="120" RowHeight="20" VScroll="1">
      <Column Name="A" Width="100"/>
    </Control>
    <Control Class="MLWindow" Name="Text" LAnchorOffset="200" RAnchorOffset="400" BAnchorOffset="100">
      <Event Name="MLNodeClick" Function="OnNodeClick"/>
      <Event Name="MouseButtonUp" Function="OnUp"/>
    </Control>
    <Control Class="IconButton" Name="Icon" LAnchorOffset="200" TAnchorOffset="100" RAnchorOffset="232" BAnchorOffset="132">
      <Event Name="GenerateTooltip" Function="OnTooltip"/>
    </Control>
    <Control Class="CashWindow" Name="Cash" LAnchorOffset="200" TAnchorOffset="140" RAnchorOffset="400" BAnchorOffset="160"/>
    <Control Class="Window" Name="Plain"/>
    <Control Class="ColorPicker" Name="Picker" TAnchorOffset="160" RAnchorOffset="200" BAnchorOffset="260">
      <Event Name="ColorChanged" Function="OnColor"/>
    </Control>
  </Form>
</Forms>"#;

const SWORD: u32 = 7001;
const SWORD_GUID: u64 = 0xabc;
const LOOT: u32 = 28;

struct Ui {
    rt: LuaRuntime,
    tree: Rc<RefCell<WindowTree>>,
    res: Rc<RefCell<UiResources>>,
    units: Rc<Units>,
}

impl Ui {
    fn new() -> Ui {
        let rows = [Item2Row { id: SWORD, name_text: 1, icon: "Icon_Sword".into(), power_level: 10, quality: 2, flags: 0x10_0000, ..Item2Row::default() }];
        let mut items = ItemData::from_rows(&rows, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
        items.texts = HashMap::from([(1, "Sword".to_owned())]);
        let channel = |id, name: &str| ChatChannelRow { id, flags: 0x1c, name: name.into(), ..Default::default() };
        let units = Units::new(Formulas::from_rows([])).with_chat_channels(vec![channel(4, "Say"), channel(LOOT, "Loot")]);
        let units = Rc::new(units);
        let record = ItemRecord { item_guid: SWORD_GUID, item_id: SWORD, location: ItemLocation { location: 1, slot: 0 }, ..ItemRecord::default() };
        units.apply(&AnyMessage::ItemAdd(ItemAdd { item: record, reason: 49 }));
        let mut currencies = CurrencyData::default();
        currencies.currencies.insert(2, CurrencyRow { text_id: 0, icon: "Icon_Renown".into(), cap: 0 });

        let mut rt = LuaRuntime::new().unwrap();
        rt.attach_units(Rc::clone(&units));
        rt.attach_items(Rc::new(items));
        rt.attach_currencies(Rc::new(currencies));
        let tree = Rc::new(RefCell::new(WindowTree::new(&["DefaultStratum"])));
        let res = Rc::new(RefCell::new(UiResources::empty()));
        rt.attach_ui(Rc::clone(&tree), Rc::clone(&res), Rc::new(Files(HashMap::from([("UI/T/T.xml".into(), FORMS.into())]))));
        rt.register(MoneyLib).unwrap();
        rt.register(ItemLib).unwrap();
        rt.register(ChatSystemLib).unwrap();
        let ui = Ui { rt, tree, res, units };
        ui.tree.borrow_mut().set_screen_size(800.0, 600.0);
        ui.run(
            r#"
            Money = require 'Money' Item = require 'Item' ChatSystemLib = require 'ChatSystemLib'
            H, Log = {}, {}
            function H:OnNodeClick(wndHandler, wndControl, strNode, tAttributes, eMouseButton)
                Log[#Log + 1] = strNode .. ' ' .. tostring(tAttributes.strIndex) .. ' ' .. eMouseButton
                return strNode == 'Taken'
            end
            function H:OnColor(wndHandler, wndControl, crNew) Color = crNew end
            function H:OnUp() Log[#Log + 1] = 'up' end
            function H:OnTooltip(wndHandler, wndControl, eType, arg, nCount) Tip = { eType, arg, nCount } end
            W = Apollo.LoadForm(XmlDoc.CreateFromFile("UI/T/T.xml"), "Main", nil, H)
            Edit, Grid, Text, Icon = W:FindChild('Input'), W:FindChild('Grid'), W:FindChild('Text'), W:FindChild('Icon')
            "#,
        );
        ui
    }

    fn run(&self, code: &str) {
        self.rt.exec("Test", "t.lua", code.as_bytes()).unwrap();
    }

    fn ask(&self, code: &str) -> String {
        let shown = |v: &mlua::Value| match v {
            mlua::Value::String(s) => s.to_string_lossy(),
            v => format!("{v:?}"),
        };
        self.rt.eval("t", code).unwrap().iter().map(shown).collect::<Vec<_>>().join(" ")
    }

    fn window(&self, name: &str) -> WindowId {
        let t = self.tree.borrow();
        t.roots().into_iter().find_map(|r| t.find_child(r, name)).unwrap()
    }

    fn click(&self, x: f32, y: f32, button: MouseButton) -> String {
        self.tree.borrow_mut().layout(&self.res.borrow());
        self.tree.borrow_mut().mouse_move(x, y);
        self.tree.borrow_mut().mouse_button(button, true);
        self.tree.borrow_mut().mouse_button(button, false);
        self.rt.dispatch_ui_events();
        self.ask("local s = table.concat(Log, '|') Log = {} return s")
    }
}

/// `GetSel` and the links as `ChatLog:HelperAppendLink` and `HelperReplaceLinks` use them.
#[test]
fn an_edit_box_keeps_what_its_links_stand_for() {
    let ui = Ui::new();
    let sel = "local s = Edit:GetSel() return s.cpBegin, s.cpEnd, s.cpCaret, s.cpAnchor";
    ui.run("Edit:SetText('look: ')");
    assert_eq!(ui.ask(sel), "Integer(6) Integer(6) Integer(6) Integer(-1)");
    ui.run("Link = { uItem = 5 } Edit:AddLink(Edit:GetSel().cpCaret, '[Sword]', Link)");
    let links = "local s = Edit:GetText() for _, l in ipairs(Edit:GetAllLinks()) do \
        s = s .. '|' .. l.iMin .. ' ' .. l.iLim .. ' ' .. l.data.uItem .. ' ' .. tostring(l.data == Link) end return s";
    assert_eq!(ui.ask(links), "look: [Sword]|7 14 5 true");
    ui.run("Edit:AddLink(0, '[Axe]', { uItem = 6 }) Edit:SetSel(0, 5)");
    assert_eq!(ui.ask(sel), "Integer(0) Integer(5) Integer(5) Integer(0)");
    assert_eq!(ui.ask(links), "[Axe]look: [Sword]|12 19 5 true|1 6 6 false");
    // What is put over a link takes it out; without its link the text stays.
    ui.run("Edit:InsertText('A ')");
    assert_eq!(ui.ask(links), "A look: [Sword]|9 16 5 true");
    ui.run("Edit:RemoveLinks()");
    assert_eq!(ui.ask(links), "A look: [Sword]");
    ui.run("Edit:AddLink(0, '[Axe]', { uItem = 6 }) Edit:SetText('new')");
    assert_eq!(ui.ask(links), "new");
}

#[test]
fn a_grid_drops_rows_by_data_and_shows_a_cell() {
    let ui = Ui::new();
    ui.run("for i = 1, 20 do Grid:AddRow('r' .. i, '', i % 2 == 0 and 'even' or i) end");
    let rows = "local s = Grid:GetRowCount() for i = 1, 3 do s = s .. ' ' .. Grid:GetCellText(i, 1) .. ' ' .. tostring(Grid:GetCellData(i, 1)) end return s";
    // As Housing does after it has filled its list.
    ui.run("Grid:EnsureCellVisible(20, 1)");
    let at = || ui.tree.borrow().get(ui.window("Grid")).unwrap().scroll_offset().1;
    assert_eq!(at(), 300.0);
    ui.run("Grid:EnsureCellVisible(3, 0)");
    assert_eq!(at(), 40.0);
    ui.run("Grid:DeleteRowsByData('even')");
    assert_eq!(ui.ask(rows), "10 r1 1 r3 3 r5 5");
    ui.run("Grid:DeleteRowsByData(3) Grid:DeleteRowsByData('none')");
    assert_eq!(ui.ask(rows), "9 r1 1 r5 5 r7 7");
}

#[test]
fn a_text_is_written_out() {
    let ui = Ui::new();
    let doogie = || ui.tree.borrow().get(ui.window("Text")).unwrap().doogie.map(|d| d.rate);
    ui.run("Text:SetAML('<P>Hello</P>') Text:BeginDoogie(200)");
    assert_eq!(doogie(), Some(200.0));
    ui.run("Text:BeginDoogie()");
    assert_eq!(doogie(), Some(50.0));
    ui.run("Text:PauseDoogie(true)");
    assert_eq!(doogie(), Some(50.0));
    ui.run("Text:StopDoogie()");
    assert_eq!(doogie(), None);
}

#[test]
fn a_click_on_text_names_its_element() {
    let ui = Ui::new();
    ui.run(
        r#"local xml = XmlDoc.new() xml:AddLine('') xml:AppendImage('Star', 20, 10) xml:AppendText('', nil, nil, { strIndex = 3 }, 'Link')
        Doc = xml:ToString()
        Text:SetAML('<Link Image="Star" Width="20" Height="10" strIndex="3"></Link><Taken Image="Star" Width="20" Height="10"></Taken>')"#,
    );
    assert_eq!(
        ui.ask("return Doc"),
        r#"<P TextColor="FFFFFFFF" Font="Default" Align="Left"><IMG Image="Star" Width="20" Height="10"/><Link strIndex="3"></Link></P>"#
    );
    assert_eq!(ui.click(205.0, 5.0, MouseButton::Left), "Link 3 0|up");
    assert_eq!(ui.click(205.0, 5.0, MouseButton::Right), "Link 3 1|up");
    // A handler that returns true has had the click.
    assert_eq!(ui.click(225.0, 5.0, MouseButton::Left), "Taken nil 0");
    assert_eq!(ui.click(300.0, 5.0, MouseButton::Left), "up");
}

#[test]
fn an_icon_button_shows_what_it_stands_for() {
    let ui = Ui::new();
    let shown = || {
        let t = ui.tree.borrow();
        let w = t.get(ui.window("Icon")).unwrap();
        let b = w.icon_button.as_ref().unwrap();
        (w.shown, b.icon.clone(), b.items)
    };
    let is = |icon: &str, items| (true, icon.to_owned(), items);
    ui.run("Icon:SetMoneyInfo(1, 500)");
    assert_eq!(shown(), is("sprLargeCashPlatinum", 0));
    ui.run("Icon:SetMoneyInfo(2, 500)");
    assert_eq!(shown(), is("Icon_Renown", 0));
    ui.run("Icon:SetMoneyInfo(9, 1)");
    assert_eq!(shown(), is("Icon_ItemMisc_bag_0004", 0));
    ui.run("Icon:SetMoneyInfo(15, 5, 1)");
    assert_eq!(shown(), is("Icon_Windows_UI_CRB_Coin_War", 0));
    ui.run("Icon:SetMoneyInfo(15, 5)");
    assert!(!shown().0);
    ui.run(&format!("Icon:SetItemInfo(Item.GetDataFromId({SWORD}), 3) Icon:SetItemInfo(nil, 2)"));
    assert_eq!(shown(), is("Icon_Sword", 3));
    // `TooltipGenerateType` 2: the item's data and the count.
    ui.tree.borrow_mut().layout(&ui.res.borrow());
    ui.tree.borrow_mut().mouse_move(210.0, 110.0);
    ui.rt.dispatch_ui_events();
    assert_eq!(ui.ask("return Tip[1], Tip[2]:GetName(), Tip[3]"), "Integer(2) Sword Integer(3)");
    ui.run("Icon:ClearInfo(0)");
    assert_eq!(shown(), is("", 0));
    ui.run("Icon:SetIcon('Other') Icon:SetItemInfo(Item.GetDataFromId(7001), 0)");
    assert_eq!(shown(), (false, String::new(), 0));
    // The other classes have no such thing.
    ui.run("W:FindChild('Plain'):SetMoneyInfo(1, 500)");
}

#[test]
fn an_amount_is_written_with_its_coins() {
    let ui = Ui::new();
    let coin = |n: u32, sprite: &str| format!(r#"{n}<IMG Image="{sprite}" Width="16" Height="16"/>"#);
    ui.run("C = W:FindChild('Cash') function Doc(...) return C:GetAMLDocForAmount(...) end");
    assert_eq!(
        ui.ask("return Doc(10203, true, 'ff2f94ac', 'CRB_InterfaceSmall', 0)"),
        format!(
            r#"<Doc><P Align="Left"TextColor="ff2f94ac" Font="CRB_InterfaceSmall" >{}{}{}</P></Doc>"#,
            coin(1, "sprCashGold"),
            coin(2, "sprCashSilver"),
            coin(3, "sprCashCopper")
        )
    );
    let head = r#"<Doc><P Align="Right"TextColor="ffffffff" Font="Default" >"#;
    let all = ["sprCashPlatinum", "sprCashGold", "sprCashSilver", "sprCashCopper"].map(|s| coin(0, s)).concat();
    assert_eq!(ui.ask("return Doc()"), format!("{head}{all}</P></Doc>"));
    // Nothing at all for nothing without its zeroes, and always in the window's currency.
    assert_eq!(ui.ask("return Doc(0, true)"), format!("{head}</P></Doc>"));
    assert_eq!(ui.ask("C:SetMoneySystem(2) return Doc(7)"), format!("{head}{}</P></Doc>", coin(7, "Icon_Renown")));
    assert_eq!(ui.ask("return pcall(Doc, {})").split(' ').next(), Some("Boolean(false)"));

    let price = |align: &str, color: &str, coins: String| {
        format!(r#"<P Align="{align}"TextColor="{color}" Font="Default" >{coins}</P>"#)
    };
    assert_eq!(
        ui.ask("return C:GetAMLDocForPrice(100, 1, 5, 2, false, nil, 1)"),
        format!(
            "<Doc>{}{}</Doc>",
            price("Center", "ffff0000", coin(1, "sprCashSilver")),
            price("Right", "ffff0000", coin(5, "Icon_Renown"))
        )
    );
    assert_eq!(
        ui.ask("return C:GetAMLDocForPrice(0, 1, 5, 2, true)"),
        format!("<Doc>{}</Doc>", price("Right", "ffb0b0b0", coin(5, "Icon_Renown")))
    );
}

/// A loot line as `ChatLog:OnChannelUpdate_Loot` posts it, and what its `OnChatMessage` finds in it.
#[test]
fn a_loot_line_links_its_item() {
    let ui = Ui::new();
    assert_eq!(ui.ask(&format!("return Item.GetDataFromId({SWORD}):GetChatLinkString()")), "<i1b59>");
    ui.run(&format!(
        "Obj = {{ OnChat = function(self, channel, t)
            for _, s in ipairs(t.arMessageSegments) do Log[#Log + 1] = s.strText .. (s.uItem and ':' .. s.uItem:GetName() or '') end
            Segment = t.arMessageSegments[2]
        end }}
        Apollo.RegisterEventHandler('ChatMessage', 'OnChat', Obj)
        ChatSystemLib.PostOnChannel({LOOT}, 'You receive ' .. Item.GetDataFromId({SWORD}):GetChatLinkString() .. '.', '')"
    ));
    ui.rt.fire_unit_events();
    assert_eq!(ui.ask("local s = table.concat(Log, '|') Log = {} return s"), "You receive |[i]:Sword|.");
    ui.run(&format!("ChatSystemLib.PostOnChannel({LOOT}, 'x <Iabc><Idef><i1>', '')"));
    ui.rt.fire_unit_events();
    // One of the player's own is that item, also one nobody has or knows stays as text.
    assert_eq!(ui.ask("return table.concat(Log, '|')"), "x |[I]:Sword|[I]|[i]");
    assert_eq!(ui.ask("return Segment.uItem:GetChatLinkString(), Segment.uItem:isInstance()"), "<Iabc> Boolean(true)");
    assert!(ui.units.drain_requests().is_empty());
}

/// Another player's item is what its record says, and is no item of the player's; so is one of the player's own once the server
/// sent it back.
#[test]
fn a_linked_item_is_as_its_record_has_it() {
    use openstar_wire::{ChatChannelId, ChatFormat, ChatFormatBody, ChatFormatItem, ChatMessage, ChatText};
    let ui = Ui::new();
    ui.run(
        "Obj = { OnChat = function(self, channel, t) Linked = t.arMessageSegments[1].uItem end }
        Apollo.RegisterEventHandler('ChatMessage', 'OnChat', Obj)",
    );
    let link = |item_guid| {
        let item = ChatFormatItem { item_guid, item_id: SWORD, unknown_34: 5 << 16 | 60, ..Default::default() };
        let text = ChatText {
            text: "[Sword]".into(),
            formats: vec![ChatFormat { start: 0, end: 7, body: ChatFormatBody::ItemFull(item) }],
            ..Default::default()
        };
        let channel = ChatChannelId { r#type: 4, id: 0 };
        ui.units.apply(&AnyMessage::ChatMessage(ChatMessage { channel, text, ..Default::default() }));
        ui.rt.fire_unit_events();
        ui.ask(
            "return Linked:GetName(), Linked:GetPowerLevel(), Linked:GetItemQuality(), Linked:isInstance(), Linked:GetChatLinkString(),
            Linked:GetDetailedInfo().tPrimary.eQuality",
        )
    };
    let shown = "Sword Integer(60) Integer(5) Boolean(false) <i1b59> Integer(5)";
    assert_eq!([link(0xdef), link(SWORD_GUID)], [shown, shown]);
    assert_eq!(ui.ask(&format!("return Item.GetDataFromId({SWORD}):GetPowerLevel()")), "Integer(10)");
}

/// `SetColor` and `GetColor` go round, where the client's `GetColor` is near white then (`spec/rules/ui-controls.md` section 6).
#[test]
fn a_color_picker_tells_what_it_is_given_and_what_the_mouse_picks() {
    let ui = Ui::new();
    ui.run("P = W:FindChild('Picker') function Hex(c) c = c:ToTable() return string.format('%.2f %.2f %.2f', c.r, c.g, c.b) end");
    let told = |set: &str| ui.ask(&format!("P:SetColor({set}) return Hex(P:GetColor())"));
    for (color, shown) in [("ff336699", "0.20 0.40 0.60"), ("ff000000", "0.00 0.00 0.00"), ("ffff0000", "1.00 0.00 0.00")] {
        assert_eq!(told(&format!("ApolloColor.new('{color}')")), shown);
    }
    // What is no colour is black.
    for none in ["nil", "7", "'NoSuchColor'"] {
        told("ApolloColor.new('ffff0000')");
        assert_eq!(told(none), "0.00 0.00 0.00", "{none}");
    }
    told("ApolloColor.new('ffff0000')");
    ui.click(100.0, 200.0, MouseButton::Left);
    ui.rt.dispatch_ui_events();
    // The middle of the field, 179 by 100: a red of about half its saturation and value.
    assert_eq!(ui.ask("return Hex(Color) == Hex(P:GetColor()), Hex(Color)"), "Boolean(true) 0.60 0.27 0.27");
    assert_eq!(ui.ask("return W:FindChild('Plain'):GetColor()"), "Nil");
}
