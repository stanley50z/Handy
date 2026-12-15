use super::{Context, Sources, TextUnavailable};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationTextPattern, IUIAutomationTextRange,
    IUIAutomationTextRangeArray, IUIAutomationValuePattern, TextPatternRangeEndpoint_End as End,
    TextPatternRangeEndpoint_Start as Start, UIA_EditControlTypeId, UIA_TextEditPatternId,
    UIA_TextPatternId, UIA_ValuePatternId,
};

/// Balance COM initialization after the accessibility objects have been released.
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// UI Automation endpoints are opaque. Measure the prefix of the same document
/// in UTF-8 without moving the editor's actual selection.
fn cursor_byte(
    document: &IUIAutomationTextRange,
    ranges: &IUIAutomationTextRangeArray,
    field: &str,
) -> Option<usize> {
    unsafe {
        if ranges.Length().ok()? != 1 {
            return None;
        }
        let caret = ranges.GetElement(0).ok()?;
        if caret.CompareEndpoints(Start, &caret, End).ok()? != 0 {
            return None;
        }
        document.MoveEndpointByRange(End, &caret, Start).ok()?;
        let prefix = document.GetText(-1).ok()?.to_string();
        field.starts_with(&prefix).then_some(prefix.len())
    }
}

/// Read the current selection and field from the same focused control.
/// ValuePattern alone exposes text but no reliable insertion point.
pub(super) fn read_text(sources: Sources, context: &mut Context) -> Result<(), TextUnavailable> {
    // All COM objects are created, used and released on this worker thread.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| TextUnavailable::Unsupported)?;
        let _apartment = Apartment;
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| TextUnavailable::Unsupported)?;
        let focused = automation
            .GetFocusedElement()
            .map_err(|_| TextUnavailable::Unsupported)?;
        if focused
            .CurrentIsPassword()
            .map_err(|_| TextUnavailable::Unsupported)?
            .as_bool()
        {
            return Err(TextUnavailable::Password);
        }
        let pattern = focused
            .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            .ok();
        let ranges = pattern.as_ref().and_then(|p| p.GetSelection().ok());
        if sources.selected {
            if let Some(ranges) = &ranges {
                context.selected = (0..ranges.Length().unwrap_or_default())
                    .filter_map(|i| {
                        ranges
                            .GetElement(i)
                            .ok()?
                            .GetText(-1)
                            .ok()
                            .map(|s| s.to_string())
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
            }
        }
        if sources.field {
            let value = focused
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .ok();
            let editable = focused.CurrentControlType().ok() == Some(UIA_EditControlTypeId)
                || focused.GetCurrentPattern(UIA_TextEditPatternId).is_ok()
                || value
                    .as_ref()
                    .is_some_and(|v| v.CurrentIsReadOnly().is_ok_and(|b| !b.as_bool()));
            if editable {
                let document = pattern.and_then(|p| p.DocumentRange().ok());
                if let Some(text) = document.as_ref().and_then(|d| d.GetText(-1).ok()) {
                    context.field = text.to_string();
                    if let Some(byte) = document
                        .zip(ranges)
                        .and_then(|(doc, ranges)| cursor_byte(&doc, &ranges, &context.field))
                    {
                        context.mark_cursor(byte);
                    }
                } else if let Some(text) = value.and_then(|v| v.CurrentValue().ok()) {
                    context.field = text.to_string();
                }
            }
        }
    }
    Ok(())
}
