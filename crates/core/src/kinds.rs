//! Coarse file kinds, by extension, for labels and filters.

pub fn of(name: &str) -> &'static str {
    let Some(ext) = crate::fsx::extension(name) else {
        return "other";
    };
    match ext.as_str() {
        "mp4" | "mov" | "mkv" | "avi" | "m4v" | "webm" | "wmv" | "flv" | "mpg" | "mpeg" | "ts" | "braw" | "mxf" => {
            "video"
        }
        "mp3" | "wav" | "aiff" | "aif" | "flac" | "m4a" | "aac" | "ogg" | "caf" => "audio",
        "jpg" | "jpeg" | "png" | "heic" | "tiff" | "tif" | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" | "psd"
        | "psb" | "gif" | "webp" | "exr" => "image",
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "7z" | "rar" | "xip" | "aar" => "archive",
        "dmg" | "iso" | "img" | "sparseimage" | "sparsebundle" | "cdr" | "toast" => "disk-image",
        "pkg" | "mpkg" | "ipsw" | "ipa" | "apk" | "aab" | "msi" | "exe" => "installer",
        "utm" | "pvm" | "vmwarevm" | "vmdk" | "vdi" | "qcow2" | "vhd" | "vhdx" | "hdd" => "vm",
        "pdf" | "doc" | "docx" | "ppt" | "pptx" | "key" | "xls" | "xlsx" | "numbers" | "pages" | "epub" | "csv" => {
            "document"
        }
        "sqlite" | "sqlite3" | "db" | "realm" | "sql" | "dump" | "bak" | "mdb" => "database",
        "photoslibrary" | "musiclibrary" | "tvlibrary" | "imovielibrary" | "fcpbundle" | "logicx" | "band" => "library",
        "xcarchive" | "dsym" | "framework" | "xcframework" | "a" | "o" | "dylib" | "so" | "wasm" | "jar" | "bin"
        | "pack" => "build",
        "gguf" | "safetensors" | "ckpt" | "onnx" | "mlmodel" | "mlpackage" | "pt" | "pth" | "h5" => "model",
        _ => "other",
    }
}
