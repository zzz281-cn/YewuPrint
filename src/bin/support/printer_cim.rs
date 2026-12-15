//! Native calls to the Windows PrintManagement provider. The selected port,
//! queue and driver are typed property values, never command-line arguments.
use super::enrollment_client::Target;
use windows::{
    Win32::System::{
        Com::*,
        Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
        Variant::VARIANT,
        Wmi::*,
    },
    core::{BSTR, Error, HRESULT, PCWSTR, Result, w},
};
struct Apartment;
impl Apartment {
    fn enter() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn params(target: &Target) -> (&'static str, Vec<(&'static str, &str)>) {
    match target {
        Target::Ipp { url } => ("AddByAdaptivePort", vec![("IppURL", url)]),
        Target::Wsd { id } => ("AddByAdaptivePort", vec![("DeviceUUID", id)]),
        Target::Usb { name, port, driver } => (
            "AddByExistingPort",
            vec![("Name", name), ("PortName", port), ("DriverName", driver)],
        ),
    }
}

const SYNC: WBEM_GENERIC_FLAG_TYPE = WBEM_FLAG_RETURN_WBEM_COMPLETE;
fn connect() -> Result<IWbemServices> {
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let empty = BSTR::new();
        let service = locator.ConnectServer(
            &BSTR::from(r"ROOT\StandardCimv2"),
            &empty,
            &empty,
            &empty,
            0,
            &empty,
            None,
        )?;
        CoSetProxyBlanket(
            &service,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )?;
        Ok(service)
    }
}

fn prepare(service: &IWbemServices, target: &Target) -> Result<(BSTR, IWbemClassObject)> {
    let (method, values) = params(target);
    unsafe {
        let mut class = None;
        service.GetObject(
            &BSTR::from("MSFT_Printer"),
            SYNC,
            None,
            Some(&mut class),
            None,
        )?;
        let class = class.ok_or_else(Error::empty)?;
        let mut signature = None;
        let name = super::win::wide(method);
        class.GetMethod(
            PCWSTR(name.as_ptr()),
            0,
            &mut signature,
            std::ptr::null_mut(),
        )?;
        let input = signature.ok_or_else(Error::empty)?.SpawnInstance(0)?;
        for (key, value) in values {
            let key = super::win::wide(key);
            input.Put(PCWSTR(key.as_ptr()), 0, &VARIANT::from(value), 0)?;
        }
        Ok((BSTR::from(method), input))
    }
}
pub fn add(target: &Target) -> Result<()> {
    let _apartment = Apartment::enter()?;
    let service = connect()?;
    let (method, input) = prepare(&service, target)?;
    unsafe {
        let mut output = None;
        service.ExecMethod(
            &BSTR::from("MSFT_Printer"),
            &method,
            SYNC,
            None,
            &input,
            Some(&mut output),
            None,
        )?;
        // Some provider versions only return an HRESULT for void methods.
        if let Some(out) = output {
            let mut code = VARIANT::default();
            match out.Get(w!("ReturnValue"), 0, &mut code, None, None) {
                Ok(()) => {
                    let value = i32::try_from(&code)
                        .map(|v| v as u32)
                        .or_else(|_| u32::try_from(&code))?;
                    if value != 0 {
                        let hr = if value > 0xffff {
                            HRESULT(value as i32)
                        } else {
                            HRESULT::from_win32(value)
                        };
                        return Err(Error::from_hresult(hr));
                    }
                }
                Err(e) if e.code().0 as u32 == 0x80041002 => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn targets() -> [Target; 3] {
        [
            Target::Ipp {
                url: "ipp://192.0.2.1/ipp/print".into(),
            },
            Target::Wsd {
                id: "urn:uuid:00000000-0000-0000-0000-000000000000".into(),
            },
            Target::Usb {
                name: "O'Brien 标签机".into(),
                port: "USB001".into(),
                driver: "Demo".into(),
            },
        ]
    }
    #[test]
    fn typed_arguments() {
        let [ipp, wsd, usb] = targets();
        assert_eq!(params(&ipp).1[0].0, "IppURL");
        assert_eq!(params(&wsd).1[0].0, "DeviceUUID");
        assert_eq!(
            params(&usb),
            (
                "AddByExistingPort",
                vec![
                    ("Name", "O'Brien 标签机"),
                    ("PortName", "USB001"),
                    ("DriverName", "Demo")
                ]
            )
        );
    }
    #[test]
    #[ignore = "requires read access to the host PrintManagement CIM schema"]
    fn local_schema_without_adding_printers() -> Result<()> {
        let _apartment = Apartment::enter()?;
        let service = connect()?;
        for target in targets() {
            prepare(&service, &target)?;
        }
        Ok(())
    }
}
