// Evita la ventana de consola adicional en Windows en release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    promptvault_lib::run();
}
