//! A count prompt (the engine's `string_input_popup` that takes digits only, a field of type `integer`) opens with the
//! typing in its box and Return confirms it, as the text prompt of a list filter does.
use crate::ui_prompt_click::showing;
use eframe::egui;
use serde_json::{Value, json};

/// The screen the engine publishes for the advanced inventory's "How many do you want to move?" (captured from
/// `bn.events`).
fn count_prompt() -> Value {
    let label = "How many do you want to move?  [Have 1] (0 to cancel)";
    let text = json!({"field_id": "field:value"});
    json!({
        "screen_id": "screen:2", "role": "dialog", "kind": "text_input", "title": label,
        "root": {"id": "form:field", "kind": "form",
            "affordances": ["bn:fill:form:field", "bn:submit:form:field"],
            "fields": [{"id": "field:value", "label": label, "value": "", "type": "integer", "max_length": 20}],
            "submit": "bn:submit:form:field"},
        "affordances": [
            {"id": "bn:fill:form:field", "label": label, "keys": [], "enabled": true, "args": {"text": text}, "expect": "boundary"},
            {"id": "bn:submit:form:field", "label": "Confirm text input", "keys": [], "enabled": true, "role": "confirm",
                "args": {"text": text}, "expect": "boundary"},
            {"id": "bn:cancel", "label": "Exit screen", "keys": ["ESC"], "enabled": true, "role": "cancel", "expect": "screen"},
            {"id": "TEXT.CONFIRM", "label": "Confirm text input", "keys": ["RETURN", "NUMPAD_6"], "enabled": true, "expect": "screen"}],
        "focus": {"component_id": "form:field"}, "context": "STRING_INPUT"
    })
}

/// The text of the fill and submit commands sent so far.
fn sent_text(script: &bn_client_egui::transport::ScriptHandle) -> Vec<(Value, Value)> {
    script
        .sent()
        .into_iter()
        .filter(|m| m["method"] == "bn.command.submit")
        .map(|m| {
            let op = &m["params"]["operation"];
            (op["affordance_id"].clone(), op["args"]["text"].clone())
        })
        .collect()
}

#[test]
fn a_digit_typed_in_a_count_prompt_reaches_the_engine_without_a_click() {
    let (mut h, script) = showing(count_prompt());
    h.event(egui::Event::Text("1".into()));
    h.run_steps(4);
    let sent = sent_text(&script);
    assert!(
        sent.iter().any(|(_, text)| text.to_string().contains('1')),
        "typing in the count prompt sent {sent:?}"
    );
}

#[test]
fn return_in_a_count_prompt_sends_the_typed_count_before_it_confirms() {
    let (mut h, script) = showing(count_prompt());
    h.event(egui::Event::Text("1".into()));
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    let sent = sent_text(&script);
    assert_eq!(
        sent.first().map(|(id, text)| (id.clone(), text.clone())),
        Some((json!("bn:fill:form:field"), json!("1"))),
        "Return in the count prompt sent {sent:?}"
    );
}
