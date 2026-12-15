use super::{Context, Sources, TextUnavailable};
use accessibility::{AXAttribute, AXUIElement, AXUIElementAttributes};
use accessibility_sys::{
    kAXSelectedTextRangeAttribute, kAXValueTypeCFRange, AXValueGetTypeID, AXValueGetValue,
};
use core_foundation::{
    base::{CFRange, TCFType},
    string::CFString,
};

/// AXSelectedTextRange is an AXValue containing a UTF-16 range.
fn cursor_offset(focused: &AXUIElement) -> Option<usize> {
    let value = focused
        .attribute(&AXAttribute::new(&CFString::new(
            kAXSelectedTextRangeAttribute,
        )))
        .ok()?;
    let mut range = CFRange::init(0, 0);
    // SAFETY: Check the object type before decoding it. AXValueGetValue
    // only writes a CFRange if the stored value matches the requested type.
    unsafe {
        if value.type_of() != AXValueGetTypeID()
            || !AXValueGetValue(
                value.as_CFTypeRef().cast_mut().cast(),
                kAXValueTypeCFRange,
                std::ptr::addr_of_mut!(range).cast(),
            )
        {
            return None;
        }
    }
    if range.length != 0 {
        return None;
    }
    usize::try_from(range.location).ok()
}

/// Read both attributes from the same element without sending keystrokes or
/// disturbing the pasteboard. A selection can also be in a read-only view.
pub(super) fn read_text(sources: Sources, context: &mut Context) -> Result<(), TextUnavailable> {
    let focused = AXUIElement::system_wide()
        .attribute(&AXAttribute::new(&CFString::new("AXFocusedUIElement")))
        .ok()
        .and_then(|value| value.downcast_into::<AXUIElement>())
        .ok_or(TextUnavailable::Unsupported)?;
    if focused
        .subrole()
        .is_ok_and(|role| role == "AXSecureTextField")
    {
        return Err(TextUnavailable::Password);
    }
    if sources.field
        && focused.role().is_ok_and(|role| {
            matches!(
                role.to_string().as_str(),
                "AXTextField" | "AXTextArea" | "AXComboBox"
            )
        })
    {
        if let Some(text) = focused
            .value()
            .ok()
            .and_then(|v| v.downcast_into::<CFString>())
        {
            context.field = text.to_string();
            if let Some(offset) = cursor_offset(&focused) {
                context.mark_cursor_at_offset(offset, char::len_utf16);
            }
        }
    }
    if sources.selected {
        if let Some(text) = focused
            .attribute(&AXAttribute::new(&CFString::new("AXSelectedText")))
            .ok()
            .and_then(|v| v.downcast_into::<CFString>())
        {
            context.selected = text.to_string();
        }
    }
    Ok(())
}
