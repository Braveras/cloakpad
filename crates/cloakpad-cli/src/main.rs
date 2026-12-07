use hidapi::HidApi;

fn main() {
    let api = HidApi::new().expect("no se pudo iniciar hidapi");
    println!("Dispositivos HID de tipo mando/joystick (usage page 0x01, usage 0x04/0x05):\n");
    let mut n = 0;
    for d in api.device_list() {
        if d.usage_page() == 0x01 && matches!(d.usage(), 0x04 | 0x05) {
            n += 1;
            println!(
                "{:04X}:{:04X}  {} ({})\n    path: {}\n",
                d.vendor_id(),
                d.product_id(),
                d.product_string().unwrap_or("?"),
                d.manufacturer_string().unwrap_or("?"),
                d.path().to_string_lossy()
            );
        }
    }
    if n == 0 {
        println!("Ninguno encontrado.");
    }
}
