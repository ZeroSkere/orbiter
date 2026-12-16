use crate::capture::{CaptureEngine, LogicalRect, SomTag};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[cfg(windows)]
use windows::Win32::{
    Foundation::HWND,
    System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED},
    UI::{
        Accessibility::{
            CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTreeWalker,
            UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId,
            UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_HyperlinkControlTypeId,
            UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId, UIA_RadioButtonControlTypeId,
            UIA_SliderControlTypeId, UIA_TabItemControlTypeId, UIA_TreeItemControlTypeId,
        },
        WindowsAndMessaging::GetForegroundWindow,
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
            let pw = if e.is_password { " [PASSWORD]" } else { "" };
            lines.push(format!(
                "#{} {} {:?}{} @ ({},{})",
                e.id, e.role, e.name, pw, e.center_x, e.center_y
            ));
        }
        lines.join("\n")
    }
}

pub struct UiaEngine {
    #[cfg(windows)]
    automation: Option<IUIAutomation>,
    pub last_snapshot: Option<UiMapSnapshot>,
}

impl UiaEngine {
    pub fn new() -> Self {
        #[cfg(windows)]
        let automation = init_uia().ok();
        Self {
            #[cfg(windows)]
            automation,
            last_snapshot: None,
        }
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

            let root = unsafe { auto.ElementFromHandle(hwnd)? };
            let walker = unsafe { auto.ControlViewWalker()? };

            let mut elements = Vec::with_capacity(max_elements.min(128));
            let cap_limit = max_elements.clamp(10, 200);
            let depth_limit = max_depth.clamp(2, 12);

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
                hwnd: hwnd.0 as isize,
                scan_ms,
                elements,
            };
            self.last_snapshot = Some(snap.clone());
            Ok(snap)
        }

        #[cfg(not(windows))]
        {
            let _ = (capture, target_hwnd, max_elements, max_depth);
            Err(anyhow!("UI Automation is Windows-only"))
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
        })
    }
}
