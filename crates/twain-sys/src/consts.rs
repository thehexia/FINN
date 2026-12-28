//! TWAIN constants, with the names and values from twain.h. Callers need the
//! capability ids and values, source messages, and the return and condition
//! codes found in [`Error::Call`](crate::Error::Call).

// Data groups.
pub const DG_CONTROL: u32 = 0x0001;
pub const DG_IMAGE: u32 = 0x0002;

// Data argument types.
pub const DAT_NULL: u16 = 0x0000;
pub const DAT_CAPABILITY: u16 = 0x0001;
pub const DAT_EVENT: u16 = 0x0002;
pub const DAT_IDENTITY: u16 = 0x0003;
pub const DAT_PARENT: u16 = 0x0004;
pub const DAT_PENDINGXFERS: u16 = 0x0005;
pub const DAT_SETUPMEMXFER: u16 = 0x0006;
pub const DAT_STATUS: u16 = 0x0008;
pub const DAT_USERINTERFACE: u16 = 0x0009;
pub const DAT_CALLBACK: u16 = 0x0010;
pub const DAT_IMAGEINFO: u16 = 0x0101;
pub const DAT_IMAGEMEMXFER: u16 = 0x0103;

// Messages.
pub const MSG_GET: u16 = 0x0001;
pub const MSG_GETCURRENT: u16 = 0x0002;
pub const MSG_GETFIRST: u16 = 0x0004;
pub const MSG_GETNEXT: u16 = 0x0005;
pub const MSG_SET: u16 = 0x0006;
pub const MSG_RESET: u16 = 0x0007;
pub const MSG_XFERREADY: u16 = 0x0101;
pub const MSG_CLOSEDSREQ: u16 = 0x0102;
pub const MSG_CLOSEDSOK: u16 = 0x0103;
pub const MSG_DEVICEEVENT: u16 = 0x0104;
pub const MSG_OPENDSM: u16 = 0x0301;
pub const MSG_CLOSEDSM: u16 = 0x0302;
pub const MSG_OPENDS: u16 = 0x0401;
pub const MSG_CLOSEDS: u16 = 0x0402;
pub const MSG_DISABLEDS: u16 = 0x0501;
pub const MSG_ENABLEDS: u16 = 0x0502;
pub const MSG_PROCESSEVENT: u16 = 0x0601;
pub const MSG_ENDXFER: u16 = 0x0701;
pub const MSG_REGISTER_CALLBACK: u16 = 0x0902;

// Containers and item types.
pub const TWON_ENUMERATION: u16 = 4;
pub const TWON_ONEVALUE: u16 = 5;
pub const TWON_DONTCARE16: u16 = 0xffff;
pub const TWON_DONTCARE32: u32 = 0xffff_ffff;
pub const TWTY_INT16: u16 = 0x0001;
pub const TWTY_UINT16: u16 = 0x0004;
pub const TWTY_BOOL: u16 = 0x0006;

// Memory flags.
pub const TWMF_APPOWNS: u32 = 0x0001;
pub const TWMF_POINTER: u32 = 0x0008;

// Identity.
pub const TWON_PROTOCOLMAJOR: u16 = 2;
pub const TWON_PROTOCOLMINOR: u16 = 4;
pub const TWLG_USA: u16 = 13;
pub const TWCY_USA: u16 = 1;

// Capabilities and their values.
pub const ICAP_XFERMECH: u16 = 0x0103;
pub const TWSX_MEMORY: u16 = 2;
pub const ICAP_PIXELFLAVOR: u16 = 0x111f;
pub const TWPF_CHOCOLATE: u16 = 0;
pub const TWPF_VANILLA: u16 = 1;

// Pixel types (`ImageInfo::pixel_type`) and compression.
pub const TWPT_BW: i16 = 0;
pub const TWPT_GRAY: i16 = 1;
pub const TWPT_RGB: i16 = 2;
pub const TWPT_PALETTE: i16 = 3;
pub const TWCP_NONE: u16 = 0;

// Return codes.
pub const TWRC_SUCCESS: u16 = 0;
pub const TWRC_FAILURE: u16 = 1;
pub const TWRC_CHECKSTATUS: u16 = 2;
pub const TWRC_CANCEL: u16 = 3;
pub const TWRC_DSEVENT: u16 = 4;
pub const TWRC_NOTDSEVENT: u16 = 5;
pub const TWRC_XFERDONE: u16 = 6;
pub const TWRC_ENDOFLIST: u16 = 7;

// Condition codes.
pub const TWCC_SUCCESS: u16 = 0;
pub const TWCC_BUMMER: u16 = 1;
pub const TWCC_LOWMEMORY: u16 = 2;
pub const TWCC_NODS: u16 = 3;
pub const TWCC_MAXCONNECTIONS: u16 = 4;
pub const TWCC_OPERATIONERROR: u16 = 5;
pub const TWCC_BADCAP: u16 = 6;
pub const TWCC_BADPROTOCOL: u16 = 9;
pub const TWCC_BADVALUE: u16 = 10;
pub const TWCC_SEQERROR: u16 = 11;
pub const TWCC_BADDEST: u16 = 12;
pub const TWCC_CAPUNSUPPORTED: u16 = 13;
pub const TWCC_CAPBADOPERATION: u16 = 14;
pub const TWCC_CAPSEQERROR: u16 = 15;
pub const TWCC_DENIED: u16 = 16;
pub const TWCC_PAPERJAM: u16 = 20;
pub const TWCC_CHECKDEVICEONLINE: u16 = 23;
pub const TWCC_NOMEDIA: u16 = 29;
