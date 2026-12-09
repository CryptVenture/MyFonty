# Cask template for the desktop app (macOS). Copy the rendered file to Casks/myfonty-desktop.rb of a tap.
# The app is only notarised when the release was built with Apple credentials; see docs/INSTALLERS.md.
cask "myfonty-desktop" do
  version "@VERSION@"
  sha256 "@SHA_DMG@"

  url "https://github.com/CryptVenture/MyFonty/releases/download/v#{version}/MyFonty_#{version}_universal.dmg"
  name "MyFonty"
  desc "Turn a folder of SVG glyphs into fonts"
  homepage "https://github.com/CryptVenture/MyFonty"

  depends_on macos: ">= :catalina"

  app "MyFonty.app"

  zap trash: [
    "~/Library/Application Support/dev.myfonty.app",
    "~/Library/Caches/dev.myfonty.app",
    "~/Library/WebKit/dev.myfonty.app",
    "~/Library/Saved Application State/dev.myfonty.app.savedState",
  ]
end
