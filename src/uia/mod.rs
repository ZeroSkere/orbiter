use crate::capture::{CaptureEngine, LogicalRect, SomTag};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::time::Duration;
use std::time::Instant;

#[cfg(windows)]
use windows::{
    core::BSTR,
    Win32::{
        Foundation::{HWND, POINT},
        System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED},
        UI::{
            Accessibility::{
                CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
                IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern,
                IUIAutomationTreeWalker, IUIAutomationValuePattern, UIA_ButtonControlTypeId,
                UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId, UIA_DataItemControlTypeId,
                UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_HyperlinkControlTypeId,
                UIA_InvokePatternId, UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId,
                UIA_RadioButtonControlTypeId, UIA_SelectionItemPatternId, UIA_SliderControlTypeId,
                UIA_TabItemControlTypeId, UIA_TextControlTypeId, UIA_TogglePatternId,
                UIA_TreeItemControlTypeId, UIA_ValuePatternId,
            },
            WindowsAndMessaging::GetForegroundWindow,
        },
    },
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiElement {
    pub id: u32,
    pub role: String,
    pub name: String,
    pub rect: LogicalRect,
    pub center_x: i32,
    pub center_y: i32,
    pub is_password: bool,
    pub enabled: bool,
    pub focused: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiMapSnapshot {
    pub hwnd: isize,
    pub scan_ms: f64,
    pub elements: Vec<UiElement>,
}

impl UiMapSnapshot {
    pub fn to_som_tags(&self) -> Vec<SomTag> {
        self.elements
            .iter()
            .map(|e| SomTag {
                id: e.id,
                rect: e.rect,
            })
            .collect()
    }

    pub fn find_by_id(&self, id: u32) -> Option<&UiElement> {
        self.elements.iter().find(|e| e.id == id)
    }

    pub fn compact_text(&self) -> String {
        let mut lines = Vec::with_capacity(self.elements.len() + 1);
        lines.push(format!(
            "ui_map ({} elements in {:.1}ms):",
            self.elements.len(),
            self.scan_ms
        ));
        for e in &self.elements {
            let mut flags = String::new();
            if e.is_password {
                flags.push_str(" [PASSWORD]");
            }
            if !e.enabled {
                flags.push_str(" [disabled]");
            }
            if e.focused {
                flags.push_str(" [focused]");
            }
            if let Some(ref v) = e.value {
                if !e.is_password && !v.is_empty() {
                    flags.push_str(&format!(" val={v:?}"));
                }
            }
            lines.push(format!(
                "#{} {} {:?}{} @ ({},{})",
                e.id, e.role, e.name, flags, e.center_x, e.center_y
            ));
        }
        lines.join("\n")
    }
}

pub struct UiaEngine {
    #[cfg(windows)]
    automation: Option<IUIAutomation>,
    pub last_snapshot: Option<UiMapSnapshot>,
    last_scan_at: Option<Instant>,
    last_scan_key: Option<(isize, usize, usize)>,
}

impl UiaEngine {
    pub fn new() -> Self {
        #[cfg(windows)]
        let automation = init_uia().ok();
        Self {
            #[cfg(windows)]
            automation,
            last_snapshot: None,
            last_scan_at: None,
            last_scan_key: None,
        }
    }

    pub fn invalidate_cache(&mut self) {
        self.last_scan_at = None;
    }

    pub fn is_ready(&self) -> bool {
        #[cfg(windows)]
        {
            self.automation.is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    /// Scans interactive UI controls in the foreground window (or a specific `hwnd`).
    /// Strictly respects `IsPassword` and caps depth/elements for `<25 ms` latency.
    pub fn scan(
        &mut self,
        capture: &CaptureEngine,
        target_hwnd: Option<isize>,
        max_elements: usize,
        max_depth: usize,
    ) -> Result<UiMapSnapshot> {
        #[cfg(windows)]
        {
            let t0 = Instant::now();
            let auto = self
                .automation
                .as_ref()
                .ok_or_else(|| anyhow!("UI Automation not initialized"))?;

            let hwnd = match target_hwnd {
                Some(h) => HWND(h as *mut core::ffi::c_void),
                None => unsafe { GetForegroundWindow() },
            };
            if hwnd.0.is_null() {
                return Err(anyhow!("no foreground window available"));
            }

            let hwnd_val = hwnd.0 as isize;
            let cap_limit = max_elements.clamp(10, 200);
            let depth_limit = max_depth.clamp(2, 12);
            let cache_key = (hwnd_val, cap_limit, depth_limit);

            // Fast sub-millisecond UIA cache hit if the same window was scanned < 900ms ago
            if self.last_scan_key == Some(cache_key) {
                if let (Some(t), Some(ref prev)) = (self.last_scan_at, &self.last_snapshot) {
                    if t.elapsed() < Duration::from_millis(900) {
                        let mut cached = prev.clone();
                        cached.scan_ms = 0.05;
                        return Ok(cached);
                    }
                }
            }

            let root = unsafe { auto.ElementFromHandle(hwnd)? };
            let walker = unsafe { auto.ControlViewWalker()? };

            let mut elements = Vec::with_capacity(max_elements.min(128));

            walk_tree(
                &walker,
                &root,
                capture,
                0,
                depth_limit,
                cap_limit,
                &mut elements,
            );

            let scan_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
            let snap = UiMapSnapshot {
                hwnd: hwnd_val,
                scan_ms,
                elements,
            };
            self.last_snapshot = Some(snap.clone());
            self.last_scan_at = Some(Instant::now());
            self.last_scan_key = Some(cache_key);
            Ok(snap)
        }

        #[cfg(not(windows))]
        {
            let _ = (capture, target_hwnd, max_elements, max_depth);
            Err(anyhow!("UI Automation is Windows-only"))
        }
    }

    /// Directly invokes a button/checkbox/tab/item at physical `(phys_x, phys_y)` via UIA
    /// (`InvokePattern` / `TogglePattern` / `SelectionItemPattern`) in `<3 ms` without moving the mouse!
    pub fn invoke_at(&self, phys_x: i32, phys_y: i32) -> Result<&'static str> {
        #[cfg(windows)]
        {
            let auto = self
                .automation
                .as_ref()
                .ok_or_else(|| anyhow!("UI Automation not initialized"))?;
            unsafe {
                let el = auto.ElementFromPoint(POINT { x: phys_x, y: phys_y })?;
                if let Ok(inv) = el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                    inv.Invoke()?;
                    return Ok("InvokePattern");
                }
                if let Ok(tog) = el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                    tog.Toggle()?;
                    return Ok("TogglePattern");
                }
                if let Ok(sel) =
                    el.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
                {
                    sel.Select()?;
                    return Ok("SelectionItemPattern");
                }
                Err(anyhow!("element does not support Invoke/Toggle/SelectionItem"))
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (phys_x, phys_y);
            Err(anyhow!("UIA direct invoke is Windows-only"))
        }
    }

    /// Directly sets text in an input control at `(phys_x, phys_y)` via `ValuePattern::SetValue`
    /// without moving the cursor or touching the clipboard.
    pub fn set_value_at(&self, phys_x: i32, phys_y: i32, text: &str) -> Result<()> {
        #[cfg(windows)]
        {
            let auto = self
                .automation
                .as_ref()
                .ok_or_else(|| anyhow!("UI Automation not initialized"))?;
            unsafe {
                let el = auto.ElementFromPoint(POINT { x: phys_x, y: phys_y })?;
                let vp = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)?;
                vp.SetValue(&BSTR::from(text))?;
                Ok(())
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (phys_x, phys_y, text);
            Err(anyhow!("UIA SetValue is Windows-only"))
        }
    }

    /// Extracts structured visible text from the target (or foreground) window — editors,
    /// SSMS/Excel data grids, labels, modal dialogs — without OCR (strictly skipping `IsPassword`).
    pub fn read_window_text(&self, target_hwnd: Option<isize>, max_chars: usize) -> Result<String> {
        #[cfg(windows)]
        {
            let auto = self
                .automation
                .as_ref()
                .ok_or_else(|| anyhow!("UI Automation not initialized"))?;
            let hwnd = match target_hwnd {
                Some(h) => HWND(h as *mut core::ffi::c_void),
                None => unsafe { GetForegroundWindow() },
            };
            if hwnd.0.is_null() {
                return Err(anyhow!("no window available"));
            }
            let root = unsafe { auto.ElementFromHandle(hwnd)? };
            let walker = unsafe { auto.ControlViewWalker()? };
            let mut chunks = Vec::new();
            let mut total = 0usize;
            let limit = max_chars.clamp(200, 12_000);
            walk_text_tree(&walker, &root, 0, 10, limit, &mut total, &mut chunks);
            Ok(chunks.join("\n"))
        }
        #[cfg(not(windows))]
        {
            let _ = (target_hwnd, max_chars);
            Err(anyhow!("UIA text extraction is Windows-only"))
        }
    }
}

#[cfg(windows)]
fn walk_text_tree(
    walker: &IUIAutomationTreeWalker,
    node: &IUIAutomationElement,
    depth: usize,
    max_depth: usize,
    max_chars: usize,
    total_chars: &mut usize,
    out: &mut Vec<String>,
) {
    if depth > max_depth || *total_chars >= max_chars {
        return;
    }
    unsafe {
        if node.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
            return;
        }
        if !node.CurrentIsOffscreen().map(|b| b.as_bool()).unwrap_or(false) {
            if let Ok(ct) = node.CurrentControlType() {
                #[allow(non_upper_case_globals)]
                let interesting = matches!(
                    ct,
                    UIA_TextControlTypeId
                        | UIA_EditControlTypeId
                        | UIA_DocumentControlTypeId
                        | UIA_DataItemControlTypeId
                        | UIA_ListItemControlTypeId
                );
                if interesting {
                    let val = node
                        .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                        .ok()
                        .and_then(|vp| vp.CurrentValue().ok())
                        .map(|b| b.to_string())
                        .filter(|s| !s.trim().is_empty());
                    let text = val.or_else(|| {
                        node.CurrentName()
                            .ok()
                            .map(|b| b.to_string())
                            .filter(|s| !s.trim().is_empty())
                    });
                    if let Some(t) = text {
                        let clean = t.trim();
                        if !clean.is_empty() && out.last().map(|l| l.as_str()) != Some(clean) {
                            *total_chars += clean.len() + 1;
                            out.push(clean.to_string());
                        }
                    }
                }
            }
        }
        if depth == max_depth || *total_chars >= max_chars {
            return;
        }
        let mut child = walker.GetFirstChildElement(node).ok();
        while let Some(c) = child {
            walk_text_tree(walker, &c, depth + 1, max_depth, max_chars, total_chars, out);
            if *total_chars >= max_chars {
                break;
            }
            child = walker.GetNextSiblingElement(&c).ok();
        }
    }
}

#[cfg(windows)]
fn init_uia() -> Result<IUIAutomation> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let auto: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        Ok(auto)
    }
}

#[cfg(windows)]
fn walk_tree(
    walker: &IUIAutomationTreeWalker,
    node: &IUIAutomationElement,
    capture: &CaptureEngine,
    depth: usize,
    max_depth: usize,
    max_elements: usize,
    out: &mut Vec<UiElement>,
) {
    if depth > max_depth || out.len() >= max_elements {
        return;
    }

    if let Some(el) = extract_if_interactive(node, capture, (out.len() + 1) as u32) {
        out.push(el);
        if out.len() >= max_elements {
            return;
        }
    }

    if depth == max_depth {
        return;
    }

    let mut child = unsafe { walker.GetFirstChildElement(node).ok() };
    while let Some(c) = child {
        walk_tree(walker, &c, capture, depth + 1, max_depth, max_elements, out);
        if out.len() >= max_elements {
            break;
        }
        child = unsafe { walker.GetNextSiblingElement(&c).ok() };
    }
}

#[cfg(windows)]
fn extract_if_interactive(
    node: &IUIAutomationElement,
    capture: &CaptureEngine,
    id: u32,
) -> Option<UiElement> {
    unsafe {
        let offscreen = node.CurrentIsOffscreen().ok()?.as_bool();
        if offscreen {
            return None;
        }

        let ctrl_type = node.CurrentControlType().ok()?;
        #[allow(non_upper_case_globals)]
        let role = match ctrl_type {
            UIA_ButtonControlTypeId => "Button",
            UIA_EditControlTypeId => "Edit",
            UIA_ComboBoxControlTypeId => "ComboBox",
            UIA_CheckBoxControlTypeId => "CheckBox",
            UIA_RadioButtonControlTypeId => "RadioButton",
            UIA_MenuItemControlTypeId => "MenuItem",
            UIA_TabItemControlTypeId => "TabItem",
            UIA_HyperlinkControlTypeId => "Link",
            UIA_ListItemControlTypeId => "ListItem",
            UIA_TreeItemControlTypeId => "TreeItem",
            UIA_SliderControlTypeId => "Slider",
            UIA_DocumentControlTypeId => "Document",
            _ => return None,
        };

        let rect = node.CurrentBoundingRectangle().ok()?;
        let pw = rect.right - rect.left;
        let ph = rect.bottom - rect.top;
        if pw < 4 || ph < 4 {
            return None;
        }

        let is_password = node
            .CurrentIsPassword()
            .map(|b| b.as_bool())
            .unwrap_or(false);

        let name = if is_password {
            String::from("[password]")
        } else {
            node.CurrentName()
                .map(|b| b.to_string())
                .unwrap_or_default()
                .trim()
                .chars()
                .take(80)
                .collect()
        };

        let enabled = node
            .CurrentIsEnabled()
            .map(|b| b.as_bool())
            .unwrap_or(true);
        let focused = node
            .CurrentHasKeyboardFocus()
            .map(|b| b.as_bool())
            .unwrap_or(false);

        let value = if is_password {
            None
        } else if matches!(role, "Edit" | "ComboBox" | "Document") {
            node.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .ok()
                .and_then(|vp| vp.CurrentValue().ok())
                .map(|b| b.to_string().trim().chars().take(60).collect::<String>())
                .filter(|s| !s.is_empty())
        } else {
            None
        };

        let (lx0, ly0) = capture.physical_to_logical(rect.left, rect.top);
        let (lx1, ly1) = capture.physical_to_logical(rect.right, rect.bottom);
        let lw = (lx1 - lx0).max(1);
        let lh = (ly1 - ly0).max(1);

        Some(UiElement {
            id,
            role: role.to_string(),
            name,
            rect: LogicalRect {
                x: lx0,
                y: ly0,
                width: lw,
                height: lh,
            },
            center_x: lx0 + lw / 2,
            center_y: ly0 + lh / 2,
            is_password,
            enabled,
            focused,
            value,
        })
    }
}
