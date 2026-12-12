//! 未確定文字列の見た目 (表示属性)。入力中は点線、変換した文節は細い下線、選んでいる文節は太い下線。

use windows::core::{implement, Result, BSTR, GUID};
use windows::Win32::Foundation::{BOOL, COLORREF, E_INVALIDARG, S_FALSE};
use windows::Win32::UI::TextServices::*;

pub const GUID_ATTR_INPUT: GUID = GUID::from_u128(0x6b1c2e7a_3d55_4c8e_9a51_2f0d8a3b4c01);
pub const GUID_ATTR_CONVERTED: GUID = GUID::from_u128(0x6b1c2e7a_3d55_4c8e_9a51_2f0d8a3b4c02);
pub const GUID_ATTR_FOCUS: GUID = GUID::from_u128(0x6b1c2e7a_3d55_4c8e_9a51_2f0d8a3b4c03);

pub const ALL: [GUID; 3] = [GUID_ATTR_INPUT, GUID_ATTR_CONVERTED, GUID_ATTR_FOCUS];

fn color(rgb: u32) -> TF_DA_COLOR {
    TF_DA_COLOR {
        r#type: TF_CT_COLORREF,
        Anonymous: TF_DA_COLOR_0 { cr: COLORREF(rgb) },
    }
}

fn none() -> TF_DA_COLOR {
    TF_DA_COLOR { r#type: TF_CT_NONE, Anonymous: TF_DA_COLOR_0 { cr: COLORREF(0) } }
}

pub fn attribute(guid: &GUID) -> Option<(TF_DISPLAYATTRIBUTE, &'static str)> {
    let mut a = TF_DISPLAYATTRIBUTE { crText: none(), crBk: none(), crLine: none(), ..Default::default() };
    if *guid == GUID_ATTR_INPUT {
        a.lsStyle = TF_LS_DOT;
        a.bAttr = TF_ATTR_INPUT;
        Some((a, "Tuinazookey入力中"))
    } else if *guid == GUID_ATTR_CONVERTED {
        a.lsStyle = TF_LS_SOLID;
        a.bAttr = TF_ATTR_CONVERTED;
        Some((a, "Tuinazookey変換済み"))
    } else if *guid == GUID_ATTR_FOCUS {
        // 朱色の太い下線だけ。背景は付けない (暗いアプリで白い地になり、文字が読めなくなるため)
        a.lsStyle = TF_LS_SOLID;
        a.fBoldLine = BOOL(1);
        a.crLine = color(0x002b47d9);
        a.bAttr = TF_ATTR_TARGET_CONVERTED;
        Some((a, "Tuinazookey選択中の文節"))
    } else {
        None
    }
}

#[implement(ITfDisplayAttributeInfo)]
pub struct AttrInfo {
    guid: GUID,
}

impl ITfDisplayAttributeInfo_Impl for AttrInfo_Impl {
    fn GetGUID(&self) -> Result<GUID> {
        Ok(self.guid)
    }
    fn GetDescription(&self) -> Result<BSTR> {
        Ok(BSTR::from(attribute(&self.guid).map(|a| a.1).unwrap_or("")))
    }
    fn GetAttributeInfo(&self, pda: *mut TF_DISPLAYATTRIBUTE) -> Result<()> {
        if pda.is_null() {
            return Err(E_INVALIDARG.into());
        }
        let (a, _) = attribute(&self.guid).ok_or(windows::core::Error::from(E_INVALIDARG))?;
        unsafe { *pda = a };
        Ok(())
    }
    fn SetAttributeInfo(&self, _pda: *const TF_DISPLAYATTRIBUTE) -> Result<()> {
        Ok(())
    }
    fn Reset(&self) -> Result<()> {
        Ok(())
    }
}

pub fn info(guid: &GUID) -> Option<ITfDisplayAttributeInfo> {
    attribute(guid)?;
    Some(AttrInfo { guid: *guid }.into())
}

#[implement(IEnumTfDisplayAttributeInfo)]
pub struct AttrEnum {
    at: std::cell::Cell<usize>,
}

impl AttrEnum {
    pub fn new() -> IEnumTfDisplayAttributeInfo {
        AttrEnum { at: std::cell::Cell::new(0) }.into()
    }
}

impl IEnumTfDisplayAttributeInfo_Impl for AttrEnum_Impl {
    fn Clone(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        Ok(AttrEnum { at: std::cell::Cell::new(self.at.get()) }.into())
    }
    fn Next(&self, ulcount: u32, rginfo: *mut Option<ITfDisplayAttributeInfo>, pcfetched: *mut u32) -> Result<()> {
        let mut n = 0u32;
        while n < ulcount && self.at.get() < ALL.len() {
            unsafe { *rginfo.add(n as usize) = info(&ALL[self.at.get()]) };
            self.at.set(self.at.get() + 1);
            n += 1;
        }
        if !pcfetched.is_null() {
            unsafe { *pcfetched = n };
        }
        if n == ulcount {
            Ok(())
        } else {
            Err(windows::core::Error::from(S_FALSE))
        }
    }
    fn Reset(&self) -> Result<()> {
        self.at.set(0);
        Ok(())
    }
    fn Skip(&self, ulcount: u32) -> Result<()> {
        self.at.set((self.at.get() + ulcount as usize).min(ALL.len()));
        Ok(())
    }
}
