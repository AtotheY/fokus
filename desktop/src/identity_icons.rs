use objc2::rc::Retained;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
use objc2_foundation::{
    NSData, NSDataBase64EncodingOptions, NSDictionary, NSPoint, NSRect, NSSize, NSString,
};



fn as_png(bitmap: &NSBitmapImageRep) -> Option<Retained<NSData>> {
    unsafe {
        bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }
}

fn data_url(png: &NSData) -> String {
    format!(
        "data:image/png;base64,{}",
        png.base64EncodedStringWithOptions(NSDataBase64EncodingOptions::empty())
    )
}

fn finder_icon(id: &str) -> Option<String> {
    let workspace = NSWorkspace::sharedWorkspace();
    let path = workspace
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?
        .path()?;
    let image = workspace.iconForFile(&path);
    let mut rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(48.0, 48.0));
    let selected = unsafe { image.CGImageForProposedRect_context_hints(&mut rect, None, None) }?;
    let bitmap = NSBitmapImageRep::initWithCGImage(objc2::AnyThread::alloc(), &selected);
    Some(data_url(&*as_png(&bitmap)?))
}

#[tauri::command]
pub async fn app_icon(id: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || objc2::rc::autoreleasepool(|_| finder_icon(&id)))
        .await
        .ok()
        .flatten()
}

#[tauri::command]
pub fn site_icon(site: String) -> Option<String> {
    // Use packaged icons or the UI's local fallback only.
    let _ = site;
    None
}
