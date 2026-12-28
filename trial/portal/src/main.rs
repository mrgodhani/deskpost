use sha2::{Digest, Sha256};
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("sandbox recognised: {}", ashpd::is_sandboxed());
    let secret = oo7::Secret::sandboxed().await?;
    println!("secret: {} bytes, sum {:x?}", secret.as_bytes().len(), &Sha256::digest(secret.as_bytes())[..6]);
    let folder = std::path::PathBuf::from(std::env::var("SNAP_USER_COMMON")?).join("data");
    std::fs::create_dir_all(&folder)?;
    let ring = oo7::Keyring::sandboxed_with_path(folder.join("trial.keyring"), secret).await?;
    let name = [("name", "trial")];
    if std::env::args().nth(1).as_deref() == Some("write") {
        ring.create_item("Trial", &name, "made-up value", true).await?;
    }
    for item in ring.search_items(&name).await? {
        println!("item: {:?}", item.secret().await?.as_str());
    }
    println!("done");
    Ok(())
}
