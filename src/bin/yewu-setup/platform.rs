use super::*;
pub use crate::host::{plain, protect, system};
use windows::{
    Win32::{NetworkManagement::WindowsFirewall::*, System::Com::*},
    core::BSTR,
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{Authorization::*, *},
};
pub struct Firewall {
    rules: INetFwRules,
    previous: Option<INetFwRule>,
    name: BSTR,
    exe: BSTR,
}
impl Firewall {
    pub fn new(root: &Path) -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let policy: INetFwPolicy2 =
                CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?;
            let rules = policy.Rules()?;
            let name = BSTR::from("页坞打印 · 局域网");
            let exe = BSTR::from(root.join("print-hub.exe").to_string_lossy().as_ref());
            let previous = match rules.Item(&name) {
                Ok(rule) => {
                    ensure!(
                        rule.ApplicationName()?
                            .to_string()
                            .eq_ignore_ascii_case(&exe.to_string()),
                        "同名防火墙规则指向其他程序"
                    );
                    Some(rule)
                }
                Err(e) if e.code().0 as u32 == 0x80070002 => None,
                Err(e) => return Err(e.into()),
            };
            Ok(Self {
                rules,
                previous,
                name,
                exe,
            })
        }
    }
    pub fn set(&self, port: Option<u16>) -> Result<()> {
        unsafe {
            if self.previous.is_some() {
                self.rules.Remove(&self.name)?;
            }
            if let Some(p) = port {
                let r: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
                r.SetName(&self.name)?;
                r.SetApplicationName(&self.exe)?;
                r.SetDirection(NET_FW_RULE_DIR_IN)?;
                r.SetProtocol(NET_FW_IP_PROTOCOL_TCP.0)?;
                r.SetLocalPorts(&BSTR::from(p.to_string()))?;
                r.SetProfiles(NET_FW_PROFILE2_PRIVATE.0)?;
                r.SetRemoteAddresses(&BSTR::from("LocalSubnet"))?;
                r.SetAction(NET_FW_ACTION_ALLOW)?;
                r.SetEnabled(true.into())?;
                self.rules.Add(&r)?;
            }
        }
        Ok(())
    }
    pub fn restore(&self) -> Result<()> {
        unsafe {
            if self.rules.Item(&self.name).is_ok() {
                self.rules.Remove(&self.name)?;
            }
            if let Some(r) = &self.previous {
                self.rules.Add(r)?;
            }
        }
        Ok(())
    }
}

pub fn trusted_owner(path: &Path) -> Result<()> {
    let mut owner = null_mut();
    let mut descriptor = null_mut();
    unsafe {
        let rc = GetNamedSecurityInfoW(
            win::wide(path).as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        );
        ensure!(rc == 0, "无法验证目录所有者 {rc}");
        let trusted = !owner.is_null()
            && (IsWellKnownSid(owner, WinBuiltinAdministratorsSid) != 0
                || IsWellKnownSid(owner, WinLocalSystemSid) != 0);
        LocalFree(descriptor);
        ensure!(trusted, "安装目录不是由系统或管理员所有");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "reads Windows firewall policy without writing rules"]
    fn inspect_firewall_without_changes() -> Result<()> {
        let root = win::folder(CSIDL_COMMON_APPDATA)?.join("PrintHub");
        let _policy = Firewall::new(&root)?;
        Ok(())
    }
}
