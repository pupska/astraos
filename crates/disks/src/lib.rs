//! What is on a disk: its parts and what they hold. Everything here works on
//! an open file, so that it can be tried on a picture of a disk.
pub mod iso;
use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;

/// Whole blocks are read: a disk does not give less.
pub fn at(f: &File, off: u64, n: usize) -> Vec<u8> { let a = off & !4095; let l = ((off - a) as usize + n).div_ceil(4096) * 4096; let mut b = vec![0u8; l]; let mut got = 0; while got < l { match f.read_at(&mut b[got..], a + got as u64) { Ok(0) | Err(_) => break, Ok(k) => got += k } } let s = (off - a) as usize; if got < s + n { return vec![0; n]; } b[s..s + n].to_vec() }
fn u16_(b: &[u8], i: usize) -> u64 { u16::from_le_bytes([b[i], b[i + 1]]) as u64 }
fn u32_(b: &[u8], i: usize) -> u64 { u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as u64 }
fn u64_(b: &[u8], i: usize) -> u64 { u64::from_le_bytes(b[i..i + 8].try_into().unwrap()) }
fn text(b: &[u8]) -> String { let e = b.iter().position(|c| *c == 0).unwrap_or(b.len()); String::from_utf8_lossy(&b[..e]).trim().to_string() }
fn wide(b: &[u8]) -> String { let v: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect(); String::from_utf16_lossy(&v) }
/// As it is written everywhere: 8-4-4-4-12.
fn uuid(b: &[u8]) -> String { let h: String = b.iter().map(|b| format!("{b:02x}")).collect(); format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32]) }
fn guid(b: &[u8]) -> String { uuid(&[b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]) }
fn unguid(s: &str) -> [u8; 16] { let h: Vec<u8> = s.bytes().filter(|c| *c != b'-').collect::<Vec<_>>().chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap_or("0"), 16).unwrap_or(0)).collect(); let mut b: [u8; 16] = h.try_into().unwrap_or([0; 16]); b[..4].reverse(); b[4..6].reverse(); b[6..8].reverse(); b }

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Fs { /// "ext4", "ntfs", "" when nothing is known
    pub kind: String, pub label: String, pub uuid: String }
/// The file system that begins here.
pub fn probe(f: &File, off: u64) -> Fs {
    let b = at(f, off, 4096); let fs = |k: &str, l: String, u: String| Fs { kind: k.into(), label: l, uuid: u }; let dash = |v: u64| format!("{:04X}-{:04X}", v >> 16, v & 0xffff);
    if &b[3..11] == b"NTFS    " { return fs("ntfs", ntfs_label(f, off, &b).unwrap_or_default(), format!("{:016X}", u64_(&b, 72))); }
    if &b[3..11] == b"EXFAT   " { return fs("exfat", exfat_label(f, off, &b).unwrap_or_default(), dash(u32_(&b, 100))); }
    if &b[3..11] == b"-FVE-FS-" { return fs("bitlocker", String::new(), String::new()); } if &b[..6] == b"LUKS\xba\xbe" { return fs("luks", String::new(), text(&b[168..208])); }
    if b[510] == 0x55 && b[511] == 0xaa && (&b[82..87] == b"FAT32" || &b[54..57] == b"FAT") { let big = &b[82..87] == b"FAT32"; let (l, i) = if big { (71, 67) } else { (43, 39) }; let n = text(&b[l..l + 11]); let n = fat_label(f, off, &b, big).unwrap_or(n); return fs("fat", if n == "NO NAME" { String::new() } else { n }, dash(u32_(&b, i))); }
    if &b[..4] == b"XFSB" { return fs("xfs", text(&b[108..120]), uuid(&b[32..48])); } if &b[32..36] == b"NXSB" { return fs("apfs", String::new(), String::new()); } if &b[512..520] == b"LABELONE" { return fs("lvm", String::new(), String::new()); } if &b[4086..4096] == b"SWAPSPACE2" { return fs("swap", String::new(), String::new()); }
    let e = &b[1024..2048]; if e[56] == 0x53 && e[57] == 0xef { return fs(if u32_(e, 96) & 0x40 != 0 { "ext4" } else if u32_(e, 92) & 4 != 0 { "ext3" } else { "ext2" }, text(&e[120..136]), uuid(&e[104..120])); }
    if &e[..2] == b"H+" || &e[..2] == b"HX" { return fs("hfs", String::new(), String::new()); }
    let c = at(f, off + 0x8000, 64); if &c[1..6] == b"CD001" { return fs("iso", text(&c[40..64]), String::new()); } let c = at(f, off + 0x10000, 0x200); if &c[0x40..0x48] == b"_BHRfS_M" { let l = at(f, off + 0x10000 + 0x12b, 256); return fs("btrfs", text(&l), uuid(&c[32..48])); } Fs::default()
}
fn fat_label(f: &File, off: u64, b: &[u8], big: bool) -> Option<String> { let ss = u16_(b, 11).max(512); let first = u16_(b, 14) + b[16] as u64 * if big { u32_(b, 36) } else { u16_(b, 22) }; let root = if big { first + (u32_(b, 44).max(2) - 2) * b[13] as u64 } else { first }; let d = at(f, off + root * ss, 4096); d.chunks_exact(32).take_while(|e| e[0] != 0).find(|e| e[0] != 0xe5 && e[11] & 0x18 == 8 && e[11] != 15).map(|e| text(&e[..11])) }
fn exfat_label(f: &File, off: u64, b: &[u8]) -> Option<String> { let (ss, sc) = (1u64 << b[108].min(12), 1u64 << b[109].min(25)); let d = at(f, off + (u32_(b, 88) + (u32_(b, 96).checked_sub(2)?) * sc) * ss, 4096); d.chunks_exact(32).find(|e| e[0] == 0x83).map(|e| wide(&e[2..2 + (e[1].min(11) as usize) * 2])) }
/// The name of an NTFS volume is in file number 3.
fn ntfs_label(f: &File, off: u64, b: &[u8]) -> Option<String> { let c = u16_(b, 11) * b[13] as u64; let rec = if (b[64] as i8) < 0 { 1u64 << -(b[64] as i8 as i32) } else { b[64] as u64 * c }; let r = at(f, off + u64_(b, 48).checked_mul(c)? + rec * 3, 1024); if &r[..4] != b"FILE" { return None; } let mut i = u16_(&r, 20) as usize; while i + 24 < 1000 { let (t, l) = (u32_(&r, i), u32_(&r, i + 4) as usize); if t == 0xffff_ffff || l == 0 { return None; } if t == 0x60 { let (n, o) = (u32_(&r, i + 16) as usize, u16_(&r, i + 20) as usize); return r.get(i + o..i + o + n).map(wide); } i += l; } None }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part { pub num: u32, pub start: u64, pub size: u64, /// a GUID, or two digits
    pub kind: String, pub name: String, pub uuid: String }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table { /// "gpt", "mbr" or ""
    pub kind: &'static str, pub parts: Vec<Part> }
pub const EFI: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
pub const LINUX: &str = "0fc63daf-8483-4772-8e79-3d69d8477de4";
pub const DATA: &str = "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7";
pub const BIOS: &str = "21686148-6449-6e6f-744e-656564454649";
/// What a part is for, in a word.
pub fn role(k: &str) -> &'static str { match k { EFI | "ef" => "efi", LINUX | "83" => "linux", DATA | "07" | "0b" | "0c" => "data", BIOS => "bios", "e3c9e316-0b5c-4db8-817d-f92df00215ae" => "msr", "de94bba4-06d1-4d40-a16a-bfd50179d6ac" | "27" => "recovery", "0657fd6d-a4ab-43c4-84e5-0933c84b4f4f" | "82" => "swap", "7c3457ef-0000-11aa-aa11-00306543ecac" => "apple", _ => "" } }

/// The parts of a disk whose blocks have `ss` bytes.
pub fn table(f: &File, ss: u64) -> Table {
    let m = at(f, 0, 512); if m[510] != 0x55 || m[511] != 0xaa { return Table::default(); }
    let h = at(f, ss, 512); if &h[..8] == b"EFI PART" { let (n, l) = (u32_(&h, 80).min(512), u32_(&h, 84).clamp(128, 4096)); let e = at(f, u64_(&h, 72).saturating_mul(ss), (n * l) as usize); let parts = (0..n as usize).filter_map(|i| { let e = &e[i * l as usize..][..128]; if e[..16].iter().all(|b| *b == 0) { return None; } let (a, z) = (u64_(e, 32), u64_(e, 40)); /* (one that goes on past every number is not a part of any disk) */ let end = z.checked_add(1)?.checked_mul(ss)?; if z < a { return None; } Some(Part { num: i as u32 + 1, start: a * ss, size: end - a * ss, kind: guid(&e[..16]), name: wide(&e[56..128]), uuid: guid(&e[16..32]) }) }).collect(); return Table { kind: "gpt", parts }; }
    // (a file system without a table ends its first block in the same way)
    if &m[3..11] == b"NTFS    " || &m[3..11] == b"EXFAT   " || &m[82..87] == b"FAT32" || &m[54..57] == b"FAT" { return Table::default(); }
    let one = |m: &[u8], i: usize| { let e = &m[446 + i * 16..][..16]; (e[4], u32_(e, 8), u32_(e, 12)) }; let mut parts = vec![]; let mut more = None;
    for i in 0..4 { let (k, s, n) = one(&m, i); if k == 0 || n == 0 { continue; } if matches!(k, 5 | 15) { more = Some(s); } else { parts.push(Part { num: i as u32 + 1, start: s * ss, size: n * ss, kind: format!("{k:02x}"), ..Default::default() }); } }
    if let Some(base) = more { let (mut next, mut num) = (base, 5); for _ in 0..60 { let m = at(f, next * ss, 512); if m[510] != 0x55 || m[511] != 0xaa { break; } let (k, s, n) = one(&m, 0); if k != 0 && n != 0 { parts.push(Part { num, start: (next + s) * ss, size: n * ss, kind: format!("{k:02x}"), ..Default::default() }); num += 1; } let (k, s, _) = one(&m, 1); if !matches!(k, 5 | 15) || s == 0 { break; } next = base + s; } }
    Table { kind: "mbr", parts }
}

fn crc(b: &[u8]) -> u32 { let mut c = !0u32; for x in b { c ^= *x as u32; for _ in 0..8 { c = if c & 1 != 0 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 }; } } !c }
fn fresh() -> [u8; 16] { let mut b = [0u8; 16]; let _ = File::open("/dev/urandom").and_then(|mut f| io::Read::read_exact(&mut f, &mut b)); b[7] = b[7] & 0x0f | 0x40; b[8] = b[8] & 0x3f | 0x80; b }
pub const MIB: u64 = 1 << 20;
/// Divides an empty disk anew: each part has its size (0: all that is left),
/// its kind and its name. Gives back where they are.
pub fn write(f: &File, size: u64, ss: u64, want: &[(u64, &str, &str)]) -> io::Result<Vec<Part>> {
    let bad = |s: &str| io::Error::new(io::ErrorKind::InvalidInput, s.to_string()); let blocks = size / ss; let tab = (128 * 128u64).div_ceil(ss); let last = (blocks.saturating_sub(tab + 1) * ss) / MIB * MIB; let fixed: u64 = want.iter().map(|w| w.0.div_ceil(MIB) * MIB).sum(); if last < MIB * 3 || fixed + MIB * 2 > last { return Err(bad("this disk is too small")); }
    let rest = last - MIB - fixed; let mut rest = Some(rest); let mut pos = MIB; let mut parts = vec![]; let mut e = vec![0u8; 128 * 128];
    for (i, (n, kind, name)) in want.iter().enumerate() { let n = if *n == 0 { rest.take().ok_or_else(|| bad("only one part can take the rest"))? } else { n.div_ceil(MIB) * MIB }; let id = fresh(); let r = &mut e[i * 128..][..128]; r[..16].copy_from_slice(&unguid(kind)); r[16..32].copy_from_slice(&id); r[32..40].copy_from_slice(&(pos / ss).to_le_bytes()); r[40..48].copy_from_slice(&((pos + n) / ss - 1).to_le_bytes()); for (j, c) in name.encode_utf16().take(35).enumerate() { r[56 + j * 2..58 + j * 2].copy_from_slice(&c.to_le_bytes()); } parts.push(Part { num: i as u32 + 1, start: pos, size: n, kind: kind.to_string(), name: name.to_string(), uuid: guid(&id) }); pos += n; }
    let id = fresh(); let head = |me: u64, other: u64, tab_at: u64| { let mut h = vec![0u8; ss as usize]; h[..8].copy_from_slice(b"EFI PART"); h[8..12].copy_from_slice(&0x10000u32.to_le_bytes()); h[12..16].copy_from_slice(&92u32.to_le_bytes()); for (o, v) in [(24, me), (32, other), (40, tab + 2), (48, blocks - tab - 2), (72, tab_at)] { h[o..o + 8].copy_from_slice(&v.to_le_bytes()); } h[56..72].copy_from_slice(&id); h[80..84].copy_from_slice(&128u32.to_le_bytes()); h[84..88].copy_from_slice(&128u32.to_le_bytes()); h[88..92].copy_from_slice(&crc(&e).to_le_bytes()); let c = crc(&h[..92]); h[16..20].copy_from_slice(&c.to_le_bytes()); h };
    // what was there before is wiped, so that nobody finds it again
    let none = vec![0u8; MIB as usize]; f.write_all_at(&none, 0)?; f.write_all_at(&none, (blocks * ss - MIB) / ss * ss)?; for p in &parts { f.write_all_at(&none, p.start)?; }
    let mut t = e.clone(); t.resize((tab * ss) as usize, 0); f.write_all_at(&t, (blocks - tab - 1) * ss)?; f.write_all_at(&head(blocks - 1, 1, blocks - tab - 1), (blocks - 1) * ss)?; f.write_all_at(&t, 2 * ss)?; f.write_all_at(&head(1, blocks - 1, 2), ss)?;
    let mut m = vec![0u8; ss as usize]; m[446 + 1] = 0; m[446 + 2] = 2; m[446 + 4] = 0xee; m[446 + 5..446 + 8].copy_from_slice(&[0xff; 3]); m[454..458].copy_from_slice(&1u32.to_le_bytes()); m[458..462].copy_from_slice(&((blocks - 1).min(u32::MAX as u64) as u32).to_le_bytes()); m[510] = 0x55; m[511] = 0xaa; f.write_all_at(&m, 0)?; f.sync_all()?; Ok(parts)
}

/// The table of a disk as it is, to change single entries of it: everything
/// else in it (other systems have things of their own there) stays as it was.
struct Gpt { ss: u64, head: Vec<u8>, tab: Vec<u8>, n: usize, l: usize }
fn wrong(s: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidInput, s.to_string()) }
impl Gpt {
    fn read(f: &File, ss: u64) -> io::Result<Gpt> {
        let one = |lba: u64| { let h = at(f, lba * ss, ss as usize); if &h[..8] != b"EFI PART" || u64_(&h, 24) != lba { return None; } let hl = u32_(&h, 12) as usize; if !(92..=512).contains(&hl) { return None; } let mut c = h[..hl].to_vec(); c[16..20].fill(0); if crc(&c) as u64 != u32_(&h, 16) { return None; }
            let (n, l) = (u32_(&h, 80) as usize, u32_(&h, 84) as usize); if !(1..=1024).contains(&n) || !(128..=4096).contains(&l) || l % 8 != 0 { return None; } let tab = at(f, u64_(&h, 72).checked_mul(ss)?, n * l); (crc(&tab) as u64 == u32_(&h, 88)).then_some(Gpt { ss, head: h, tab, n, l }) };
        // both have to be whole: with only one of them something is wrong with this disk
        let a = one(1).ok_or_else(|| wrong("the partition table of this disk is damaged"))?; let b = one(u64_(&a.head, 32)).ok_or_else(|| wrong("the partition table of this disk is damaged"))?; if a.tab != b.tab { return Err(wrong("the partition table of this disk is damaged")); } Ok(a)
    }
    fn at(&self, num: u32) -> io::Result<usize> { let i = (num as usize).wrapping_sub(1); if i >= self.n || self.tab[i * self.l..][..16].iter().all(|b| *b == 0) { return Err(wrong("this partition is no longer there")); } Ok(i * self.l) }
    /// Every part, as first and last block, in the order they lie on the disk.
    fn used(&self) -> Vec<(u64, u64)> { let mut v: Vec<(u64, u64)> = (0..self.n).map(|i| &self.tab[i * self.l..][..128]).filter(|e| e[..16].iter().any(|b| *b != 0)).map(|e| (u64_(e, 32), u64_(e, 40))).collect(); v.sort(); v }
    fn part(&self, num: u32) -> Part { let e = &self.tab[(num as usize - 1) * self.l..][..128]; Part { num, start: u64_(e, 32) * self.ss, size: (u64_(e, 40) + 1 - u64_(e, 32)) * self.ss, kind: guid(&e[..16]), name: wide(&e[56..128]), uuid: guid(&e[16..32]) } }
    /// The copy at the end first: whatever happens, one of the two is whole.
    fn save(&mut self, f: &File) -> io::Result<()> {
        let used = self.used(); let (lo, hi) = (u64_(&self.head, 40), u64_(&self.head, 48)); if used.iter().any(|(a, b)| *a < lo || *b > hi || b < a) || used.windows(2).any(|w| w[0].1 >= w[1].0) { return Err(wrong("the partitions of this disk overlap")); }
        let (ss, other, hl) = (self.ss, u64_(&self.head, 32), u32_(&self.head, 12) as usize); let old = at(f, other * ss, ss as usize); let mut t = self.tab.clone(); t.resize(t.len().div_ceil(ss as usize) * ss as usize, 0); let sum = crc(&self.tab);
        for (me, you, tab) in [(other, 1, u64_(&old, 72)), (1, other, u64_(&self.head, 72))] {
            let mut h = self.head.clone(); h[24..32].copy_from_slice(&me.to_le_bytes()); h[32..40].copy_from_slice(&you.to_le_bytes()); h[72..80].copy_from_slice(&tab.to_le_bytes()); h[88..92].copy_from_slice(&sum.to_le_bytes()); h[16..20].fill(0); let c = crc(&h[..hl]); h[16..20].copy_from_slice(&c.to_le_bytes());
            f.write_all_at(&t, tab * ss)?; f.write_all_at(&h, me * ss)?; f.sync_all()?;
        } Ok(())
    }
}
/// Where nothing is: start and size, at whole MiB, in the order on the disk.
pub fn rooms(f: &File, ss: u64) -> Vec<(u64, u64)> {
    let Ok(g) = Gpt::read(f, ss) else { return vec![] }; let (mut pos, end) = (u64_(&g.head, 40) * ss, (u64_(&g.head, 48) + 1) * ss); let mut v = vec![]; let mut room = |a: u64, b: u64| { let (a, b) = (a.div_ceil(MIB).max(1) * MIB, b / MIB * MIB); if b > a { v.push((a, b - a)); } };
    for (a, b) in g.used() { room(pos, a * ss); pos = pos.max((b + 1) * ss); } room(pos, end); v
}
/// A new part in a room. Its number is the first that is free.
pub fn add(f: &File, ss: u64, start: u64, size: u64, kind: &str, name: &str) -> io::Result<Part> {
    let mut g = Gpt::read(f, ss)?; if start % MIB != 0 || size < MIB || !rooms(f, ss).iter().any(|r| start >= r.0 && start + size <= r.0 + r.1) { return Err(wrong("there is no room for it")); }
    let i = (0..g.n).find(|i| g.tab[i * g.l..][..16].iter().all(|b| *b == 0)).ok_or_else(|| wrong("this disk has too many partitions"))?; let l = g.l; let e = &mut g.tab[i * l..][..l]; e.fill(0); e[..16].copy_from_slice(&unguid(kind)); e[16..32].copy_from_slice(&fresh()); e[32..40].copy_from_slice(&(start / ss).to_le_bytes()); e[40..48].copy_from_slice(&((start + size) / ss - 1).to_le_bytes()); called(e, name);
    // what was there before is wiped, so that nobody finds it again
    let none = vec![0u8; MIB as usize]; f.write_all_at(&none, start)?; f.write_all_at(&none, (start + size - MIB) / 4096 * 4096)?; g.save(f)?; Ok(g.part(i as u32 + 1))
}
fn called(e: &mut [u8], name: &str) { e[56..128].fill(0); for (k, c) in name.encode_utf16().take(35).enumerate() { e[56 + k * 2..58 + k * 2].copy_from_slice(&c.to_le_bytes()); } }
pub fn remove(f: &File, ss: u64, num: u32) -> io::Result<()> { let mut g = Gpt::read(f, ss)?; let (a, l) = (g.at(num)?, g.l); g.tab[a..a + l].fill(0); g.save(f) }
/// Its end moves, its beginning stays.
pub fn resize(f: &File, ss: u64, num: u32, size: u64) -> io::Result<Part> { let mut g = Gpt::read(f, ss)?; let a = g.at(num)?; let first = u64_(&g.tab, a + 32); if size < MIB || size % ss != 0 { return Err(wrong("not a size for a partition")); } g.tab[a + 40..a + 48].copy_from_slice(&(first + size / ss - 1).to_le_bytes()); g.save(f)?; Ok(g.part(num)) }
/// What it is for, and its name.
pub fn mark(f: &File, ss: u64, num: u32, kind: &str, name: &str) -> io::Result<()> { let mut g = Gpt::read(f, ss)?; let a = g.at(num)?; g.tab[a..a + 16].copy_from_slice(&unguid(kind)); let e = &mut g.tab[a..a + 128]; called(e, name); g.save(f) }

#[cfg(test)]
mod tests {
    use super::*;
    fn disk(n: u64) -> (std::path::PathBuf, File) { let p = std::env::temp_dir().join(format!("astra-disk-{}-{n}", std::process::id())); let f = File::options().create(true).truncate(true).read(true).write(true).open(&p).unwrap(); f.set_len(n).unwrap(); (p, f) }
    #[test] fn a_damaged_table() { use std::os::unix::fs::FileExt; let n = 64 * MIB + 512 * 7; let (p, f) = disk(n); write(&f, n, 512, &[(8 * MIB, EFI, "a"), (0, LINUX, "b")]).unwrap(); let at = u64_(&at(&f, 512, 512), 72) * 512; for z in [u64::MAX, u64::MAX / 512, 1 << 60] { f.write_all_at(&z.to_le_bytes(), at + 128 + 40).unwrap(); let t = table(&f, 512); assert_eq!((t.parts.len(), t.parts[0].name.as_str()), (1, "a"), "{z}"); } std::fs::remove_file(p).unwrap(); }
    #[test] fn sums() { assert_eq!(crc(b"123456789"), 0xcbf4_3926); assert_eq!(guid(&unguid(EFI)), EFI); }
    #[test] fn there_and_back() { for ss in [512u64, 4096] { let (p, f) = disk(300 * MIB + ss * 3); assert_eq!(table(&f, ss), Table::default()); let w = write(&f, 300 * MIB + ss * 3, ss, &[(MIB, BIOS, "boot"), (64 * MIB, EFI, "EFI"), (0, LINUX, "astraOS è qui")]).unwrap(); let t = table(&f, ss); assert_eq!(t.kind, "gpt"); assert_eq!(t.parts, w); assert_eq!(w[1].start, 2 * MIB); assert!(w[2].start + w[2].size <= 300 * MIB); assert_eq!(probe(&f, w[2].start), Fs::default()); std::fs::remove_file(p).unwrap(); } }
    #[test] fn one_after_the_other() { for ss in [512u64, 4096] { let n = 400 * MIB; let (p, f) = disk(n + ss); let q = p.with_extension("two"); std::fs::rename(&p, &q).unwrap(); let p = q;
        let w = write(&f, n + ss, ss, &[(100 * MIB, EFI, "EFI system partition"), (200 * MIB, DATA, "Basic data partition"), (50 * MIB, "de94bba4-06d1-4d40-a16a-bfd50179d6ac", "")]).unwrap(); let end = n / MIB - 1; assert_eq!(rooms(&f, ss).len(), 1); assert_eq!(rooms(&f, ss)[0].0, 351 * MIB); assert!(rooms(&f, ss)[0].1 >= (end - 352) * MIB);
        // something only they know about: the attributes
        let mut g = Gpt::read(&f, ss).unwrap(); g.tab[2 * 128 + 48] = 1; g.tab[2 * 128 + 55] = 0x80; g.save(&f).unwrap();
        // the middle one gives something away, and two parts go there
        assert_eq!(resize(&f, ss, 2, 120 * MIB).unwrap().uuid, w[1].uuid); let r = rooms(&f, ss); assert_eq!(r[0], (221 * MIB, 80 * MIB)); assert!(add(&f, ss, 221 * MIB, 81 * MIB, LINUX, "x").is_err()); assert!(add(&f, ss, 200 * MIB, 8 * MIB, LINUX, "x").is_err());
        let a = add(&f, ss, 221 * MIB, 20 * MIB, EFI, "ESP").unwrap(); let b = add(&f, ss, 241 * MIB, 60 * MIB, LINUX, "astraOS").unwrap(); assert_eq!((a.num, b.num), (4, 5)); assert!(resize(&f, ss, 2, 121 * MIB).is_err());
        let t = table(&f, ss); assert_eq!(t.parts.len(), 5); assert_eq!(t.parts[0], w[0]); assert_eq!(t.parts[2], w[2]); assert_eq!(t.parts[4], b); let g = Gpt::read(&f, ss).unwrap(); assert_eq!((g.tab[2 * 128 + 48], g.tab[2 * 128 + 55]), (1, 0x80));
        // the copy at the end is as good as the first: with the first gone it says the same
        let h = Gpt::read(&f, ss).unwrap(); let o = u64_(&h.head, 32); let back = at(&f, o * ss, ss as usize); assert_eq!(at(&f, u64_(&back, 72) * ss, g.tab.len()), g.tab);
        remove(&f, ss, 4).unwrap(); assert!(remove(&f, ss, 4).is_err()); mark(&f, ss, 5, DATA, "Files").unwrap(); let t = table(&f, ss); assert_eq!(t.parts.len(), 4); assert_eq!((t.parts[3].kind.as_str(), t.parts[3].name.as_str()), (DATA, "Files")); assert_eq!(add(&f, ss, 221 * MIB, MIB, DATA, "again").unwrap().num, 4);
        // a damaged one is left alone
        f.write_all_at(&[1], ss * 2 + 60).unwrap(); assert!(add(&f, ss, 230 * MIB, MIB, DATA, "x").is_err() && rooms(&f, ss).is_empty()); std::fs::remove_file(p).unwrap(); } }
    #[test] fn too_small() { let (p, f) = disk(2 * MIB); assert!(write(&f, 2 * MIB, 512, &[(0, DATA, "x")]).is_err()); std::fs::remove_file(p).unwrap(); }
}
