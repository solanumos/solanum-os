use std::path::{Path, PathBuf};

use crate::confirm::FOLDER;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places(PathBuf);

impl Default for Places {
    fn default() -> Places {
        Places::under(Path::new("/"))
    }
}

impl Places {
    pub fn under(root: &Path) -> Places {
        Places(root.to_path_buf())
    }

    pub fn root(&self) -> PathBuf {
        self.0.clone()
    }

    pub fn apt_lock(&self) -> PathBuf {
        self.0.join("var/lib/dpkg/lock-frontend")
    }

    pub fn mounts(&self) -> PathBuf {
        self.0.join("proc/self/mountinfo")
    }

    pub fn ciphers(&self) -> PathBuf {
        self.0.join("proc/crypto")
    }

    pub fn blocks(&self) -> PathBuf {
        self.0.join("sys/class/block")
    }

    pub fn btrfs(&self) -> PathBuf {
        self.0.join("sys/fs/btrfs")
    }

    pub fn tpm_driver(&self) -> PathBuf {
        self.0.join("sys/class/tpm/tpm0/device")
    }

    pub fn devices(&self) -> PathBuf {
        self.0.join("dev")
    }

    pub fn device(&self, path: &str) -> Option<PathBuf> {
        Some(self.devices().join(path.strip_prefix("/dev/")?))
    }

    pub fn tpm(&self) -> PathBuf {
        self.0.join("dev/tpmrm0")
    }

    pub fn tpm_tools(&self) -> PathBuf {
        self.0.join("usr/bin/tpm2")
    }

    pub fn plymouth(&self) -> PathBuf {
        self.0.join("usr/sbin/plymouthd")
    }

    pub fn plymouth_settings(&self) -> PathBuf {
        self.0.join("etc/plymouth/plymouthd.conf")
    }

    pub fn splash_theme(&self) -> PathBuf {
        self.0
            .join("usr/share/plymouth/themes/solanum/solanum.plymouth")
    }

    pub fn splash(&self) -> PathBuf {
        self.0.join("var/lib/solanum/system/splash")
    }

    pub fn refused(&self, release: &str) -> PathBuf {
        self.0.join("var/lib/solanum/system/refused").join(release)
    }

    pub fn boot_colours(&self) -> PathBuf {
        self.0.join("var/lib/solanum/system/colours")
    }

    pub fn boot_templates(&self) -> PathBuf {
        self.0.join("usr/share/solanum/templates/system")
    }

    pub fn code_font(&self) -> PathBuf {
        self.0
            .join("usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf")
    }

    pub fn body_font(&self) -> PathBuf {
        self.0
            .join("usr/share/fonts/truetype/ibm-plex/IBMPlexSans-Regular.ttf")
    }

    pub fn menu_font(&self) -> PathBuf {
        self.0
            .join("usr/share/fonts/truetype/ibm-plex/IBMPlexSans-Text.ttf")
    }

    pub fn grub_theme(&self) -> PathBuf {
        self.0.join("boot/grub/themes/solanum")
    }

    pub fn keyboard(&self) -> PathBuf {
        self.0.join("etc/default/keyboard")
    }

    pub fn console(&self) -> PathBuf {
        self.0.join("etc/default/console-setup")
    }

    pub fn keymaps(&self) -> PathBuf {
        self.0.join("etc/console-setup")
    }

    pub fn crypttab(&self) -> PathBuf {
        self.0.join("etc/crypttab")
    }

    pub fn boot(&self) -> PathBuf {
        self.0.join("boot")
    }

    pub fn grub_menu(&self) -> PathBuf {
        self.0.join("boot/grub/grub.cfg")
    }

    pub fn grub_environment(&self) -> PathBuf {
        self.0.join("boot/grub/grubenv")
    }

    pub fn grub_settings(&self) -> PathBuf {
        self.0.join("etc/default/grub")
    }

    pub fn more_grub_settings(&self) -> PathBuf {
        self.0.join("etc/default/grub.d")
    }

    pub fn modules(&self) -> PathBuf {
        self.0.join("lib/modules")
    }

    pub fn built_modules(&self, release: &str) -> PathBuf {
        self.modules().join(release).join("updates/dkms")
    }

    pub fn module(&self, name: &str) -> PathBuf {
        self.0.join("sys/module").join(name)
    }

    pub fn driver_source(&self) -> PathBuf {
        self.0.join("var/lib/dkms/nvidia")
    }

    pub fn driver_notes(&self) -> PathBuf {
        self.0.join("var/lib/solanum/system/driver")
    }

    pub fn driver_now(&self) -> PathBuf {
        self.0.join("run/solanum-driver")
    }

    pub fn loaded(&self) -> PathBuf {
        self.0.join("proc/modules")
    }

    pub fn aside(&self) -> PathBuf {
        self.0.join("run/solanum")
    }

    pub fn seen(&self) -> PathBuf {
        self.0.join(FOLDER.trim_start_matches('/'))
    }

    pub fn dracut(&self) -> bool {
        self.0.join("etc/kernel/postinst.d/dracut").exists()
            && !self.0.join("usr/sbin/update-initramfs").exists()
    }
}
