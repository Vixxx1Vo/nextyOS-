#![no_std]
#![no_main]

use core::{arch::{asm, global_asm}, panic::PanicInfo, ptr};

const MB2_MAGIC: u32 = 0x36d76289;
const COM1: u16 = 0x3f8;

global_asm!(
r#"
.section .multiboot2_header,"a"
.balign 8
mb2_header_start:
.long 0xe85250d6
.long 0
.long mb2_header_end - mb2_header_start
.long -(0xe85250d6 + (mb2_header_end - mb2_header_start))
.short 5
.short 0
.long 20
.long 1024
.long 768
.long 32
.short 0
.short 0
.long 8
mb2_header_end:
.section .text
.global _start
.type _start,@function
_start:
cli
cld
mov $stack_top, %rsp
and $-16, %rsp
mov %eax, %edi
mov %ebx, %esi
call rescue_main
1: hlt
jmp 1b
"#
);

#[derive(Clone, Copy)]
struct Fb { addr: usize, pitch: usize, width: usize, height: usize }

static mut FB: Option<Fb> = None;
static mut X: usize = 8;
static mut Y: usize = 8;
static mut SHIFT: bool = false;

unsafe fn outb(port: u16, value: u8) {
    asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags));
}
unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack, preserves_flags));
    value
}
fn serial_init() {
    unsafe {
        outb(COM1+1,0); outb(COM1+3,0x80); outb(COM1,1); outb(COM1+1,0);
        outb(COM1+3,3); outb(COM1+2,0xc7); outb(COM1+4,0x0b);
    }
}
fn serial_byte(b: u8) {
    unsafe {
        let mut n=0;
        while inb(COM1+5)&0x20==0 && n<100_000 { n+=1; }
        outb(COM1,b);
    }
}
fn serial(s: &str) {
    for b in s.bytes() { if b==b'\n' { serial_byte(b'\r'); } serial_byte(b); }
}
fn glyph(c: u8) -> [u8;7] {
    match c.to_ascii_uppercase() {
        b'A'=>[14,17,17,31,17,17,17], b'B'=>[30,17,17,30,17,17,30],
        b'C'=>[14,17,16,16,16,17,14], b'D'=>[30,17,17,17,17,17,30],
        b'E'=>[31,16,16,30,16,16,31], b'F'=>[31,16,16,30,16,16,16],
        b'G'=>[14,17,16,23,17,17,15], b'H'=>[17,17,17,31,17,17,17],
        b'I'=>[14,4,4,4,4,4,14], b'J'=>[7,2,2,2,18,18,12],
        b'K'=>[17,18,20,24,20,18,17], b'L'=>[16,16,16,16,16,16,31],
        b'M'=>[17,27,21,21,17,17,17], b'N'=>[17,25,21,19,17,17,17],
        b'O'=>[14,17,17,17,17,17,14], b'P'=>[30,17,17,30,16,16,16],
        b'Q'=>[14,17,17,17,21,18,13], b'R'=>[30,17,17,30,20,18,17],
        b'S'=>[15,16,16,14,1,1,30], b'T'=>[31,4,4,4,4,4,4],
        b'U'=>[17,17,17,17,17,17,14], b'V'=>[17,17,17,17,17,10,4],
        b'W'=>[17,17,17,21,21,21,10], b'X'=>[17,17,10,4,10,17,17],
        b'Y'=>[17,17,10,4,4,4,4], b'Z'=>[31,1,2,4,8,16,31],
        b'0'=>[14,17,19,21,25,17,14], b'1'=>[4,12,4,4,4,4,14],
        b'2'=>[14,17,1,2,4,8,31], b'3'=>[30,1,1,14,1,1,30],
        b'4'=>[2,6,10,18,31,2,2], b'5'=>[31,16,16,30,1,1,30],
        b'6'=>[14,16,16,30,17,17,14], b'7'=>[31,1,2,4,8,8,8],
        b'8'=>[14,17,17,14,17,17,14], b'9'=>[14,17,17,15,1,1,14],
        b':'=>[0,4,4,0,4,4,0], b'.'=>[0,0,0,0,0,12,12],
        b'/'=>[1,2,2,4,8,8,16], b'-'=>[0,0,0,31,0,0,0],
        b'_'=>[0,0,0,0,0,0,31], b'>'=>[16,8,4,2,4,8,16],
        b'<'=>[1,2,4,8,4,2,1], b'?'=>[14,17,1,2,4,0,4],
        b'!'=>[4,4,4,4,4,0,4], b' '=>[0;7],
        _=>[31,17,21,21,21,17,31]
    }
}
fn pixel(x:usize,y:usize,color:u32) {
    unsafe { if let Some(f)=FB {
        if x<f.width && y<f.height {
            ptr::write_volatile((f.addr+y*f.pitch+x*4) as *mut u32,color);
        }
    }}
}
fn clear() {
    unsafe {
        if let Some(f)=FB { for y in 0..f.height { for x in 0..f.width { pixel(x,y,0x00101824); } } }
        X=8; Y=8;
    }
}
fn put(c:u8) {
    let rows=glyph(c);
    let x=unsafe{X}; let y=unsafe{Y};
    for (dy,row) in rows.iter().enumerate() {
        for dx in 0..5 { pixel(x+dx,y+dy,if row&(1<<(4-dx))!=0 {0x00d8e6f3} else {0x00101824}); }
    }
    unsafe { X+=8; }
}
fn newline() {
    unsafe { X=8; Y+=12; if let Some(f)=FB { if Y+10>=f.height { clear(); } } }
}
fn write(s:&str) {
    serial(s);
    for b in s.bytes() { if b==b'\n' { newline(); } else { put(b); } }
}
fn framebuffer(info:u32) {
    if info==0 { return; }
    unsafe {
        let total=ptr::read_unaligned(info as *const u32) as usize;
        let mut off=8usize;
        while off+8<=total {
            let tag=(info as *const u8).add(off);
            let kind=ptr::read_unaligned(tag as *const u32);
            let size=ptr::read_unaligned(tag.add(4) as *const u32) as usize;
            if size<8 { break; }
            if kind==8 && size>=32 {
                let addr=ptr::read_unaligned(tag.add(8) as *const u64) as usize;
                let pitch=ptr::read_unaligned(tag.add(16) as *const u32) as usize;
                let width=ptr::read_unaligned(tag.add(20) as *const u32) as usize;
                let height=ptr::read_unaligned(tag.add(24) as *const u32) as usize;
                if addr!=0 && width>0 && height>0 && *tag.add(28)==32 && *tag.add(29)==1 {
                    FB=Some(Fb{addr,pitch,width,height});
                }
                break;
            }
            off=off.saturating_add((size+7)&!7);
        }
    }
}
fn keyboard_init() {
    unsafe {
        let mut n=0;
        while inb(0x64)&2!=0 && n<100_000 { n+=1; }
        outb(0x64,0xae);
        let mut d=0;
        while d<32 && inb(0x64)&1!=0 { let _=inb(0x60); d+=1; }
    }
}
fn key(code:u8,shift:bool)->Option<u8> {
    let c=match code {
        0x02=>b'1',0x03=>b'2',0x04=>b'3',0x05=>b'4',0x06=>b'5',0x07=>b'6',0x08=>b'7',0x09=>b'8',0x0a=>b'9',0x0b=>b'0',
        0x0c=>b'-',0x10=>b'q',0x11=>b'w',0x12=>b'e',0x13=>b'r',0x14=>b't',0x15=>b'y',0x16=>b'u',0x17=>b'i',0x18=>b'o',0x19=>b'p',
        0x1e=>b'a',0x1f=>b's',0x20=>b'd',0x21=>b'f',0x22=>b'g',0x23=>b'h',0x24=>b'j',0x25=>b'k',0x26=>b'l',
        0x2c=>b'z',0x2d=>b'x',0x2e=>b'c',0x2f=>b'v',0x30=>b'b',0x31=>b'n',0x32=>b'm',
        0x33=>b',',0x34=>b'.',0x35=>b'/',0x39=>b' ',_=>return None
    };
    Some(if shift {c.to_ascii_uppercase()} else {c})
}
fn reboot()->! {
    unsafe { let mut n=0; while inb(0x64)&2!=0 && n<100_000 {n+=1;} outb(0x64,0xfe); }
    loop { unsafe {asm!("cli; hlt",options(nomem,nostack));} }
}
fn command(buf:&[u8]) {
    match core::str::from_utf8(buf).unwrap_or("").trim() {
        "help"=>write("COMMANDS: HELP STATUS CLEAR REBOOT HALT\n"),
        "status"=>write("NEXTYOS RESCUE KERNEL\nX86_64 MULTIBOOT2\nFRAMEBUFFER ACTIVE IF GOP TAG PRESENT\nI8042 KEYBOARD POLLING ACTIVE\n"),
        "clear"=>clear(),
        "reboot"=>{write("REBOOTING\n");reboot()},
        "halt"=>{write("HALTED - RESET TO CONTINUE\n");loop{unsafe{asm!("cli; hlt",options(nomem,nostack));}}},
        ""=>{},
        _=>write("UNKNOWN COMMAND. TYPE HELP.\n")
    }
}
#[no_mangle]
pub extern "C" fn rescue_main(magic:u32,info:u32)->! {
    serial_init();
    if magic!=MB2_MAGIC { write("ERROR: INVALID MULTIBOOT2 MAGIC\n"); loop{unsafe{asm!("cli; hlt",options(nomem,nostack));}} }
    framebuffer(info);
    clear();
    write("NEXTYOS RESCUE KERNEL\nFREESTANDING X86_64 CONSOLE\nTYPE HELP FOR COMMANDS\n\n");
    keyboard_init();
    let mut line=[0u8;80]; let mut len=0usize;
    loop {
        write("rescue> ");
        loop {
            let status=unsafe{inb(0x64)};
            if status&1==0 {continue;}
            let scan=unsafe{inb(0x60)};
            if scan==0x2a||scan==0x36 {unsafe{SHIFT=true};continue;}
            if scan==0xaa||scan==0xb6 {unsafe{SHIFT=false};continue;}
            if scan&0x80!=0 {continue;}
            if scan==0x1c {write("\n");command(&line[..len]);len=0;break;}
            if scan==0x0e {
                if len>0 {len-=1;unsafe{X=X.saturating_sub(8)};let x=unsafe{X};let y=unsafe{Y};for dy in 0..8{for dx in 0..8{pixel(x+dx,y+dy,0x00101824);}}}
                continue;
            }
            if let Some(c)=key(scan,unsafe{SHIFT}) {
                if len<line.len() {line[len]=c;len+=1;put(c);serial_byte(c);}
            }
        }
    }
}
#[panic_handler]
fn panic(_: &PanicInfo)->! {
    serial("\nRESCUE KERNEL PANIC\n");
    loop {unsafe{asm!("cli; hlt",options(nomem,nostack));}}
}
