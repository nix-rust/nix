use cfg_aliases::cfg_aliases;

fn main() {
    cfg_aliases! {
        android: { target_os = "android" },
        dragonfly: { target_os = "dragonfly" },
        ios: { target_os = "ios" },
        freebsd: { target_os = "freebsd" },
        illumos: { target_os = "illumos" },
        linux: { target_os = "linux" },
        macos: { target_os = "macos" },
        netbsd: { target_os = "netbsd" },
        openbsd: { target_os = "openbsd" },
        solaris: { target_os = "solaris" },
        watchos: { target_os = "watchos" },
        tvos: { target_os = "tvos" },
        visionos: { target_os = "visionos" },
        qnx: { target_os = "qnx" }, // QNX8
        nto: { target_os = "nto" }, // QNX7
        nto_iopkt: { target_env = "nto71" }, // QNX7.1 with iopkt
        nto_iosock: { target_env = "nto71_iosock" }, // QNX7.1 with iosock

        // cfg aliases we would like to use
        apple_targets: { any(ios, macos, watchos, tvos, visionos) },
        bsd: { any(freebsd, dragonfly, netbsd, openbsd, apple_targets) },
        bsd_without_apple: { any(freebsd, dragonfly, netbsd, openbsd) },
        linux_android: { any(android, linux) },
        freebsdlike: { any(dragonfly, freebsd) },
        netbsdlike: { any(netbsd, openbsd) },
        solarish: { any(illumos, solaris) },
        anyqnx: { any(qnx, nto) },
        qnx_iosock: { any(qnx, nto_iosock) },
    }

    // Below are custom cfg values set during some CI steps.
    println!("cargo:rustc-check-cfg=cfg(fbsd14)");
    println!("cargo:rustc-check-cfg=cfg(qemu)");
    // Cygwin target, added in 1.86, qnx target in 1.97
    println!(
        "cargo:rustc-check-cfg=cfg(target_os, values(\"cygwin\", \"qnx\"))"
    );
}
