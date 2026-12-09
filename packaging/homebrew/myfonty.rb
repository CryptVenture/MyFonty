# Template: scripts/render-manifests.sh fills @VERSION@ and the checksums. Copy the rendered file to
# Formula/myfonty.rb of a tap (e.g. github.com/CryptVenture/homebrew-tap); see docs/RELEASING.md.
class Myfonty < Formula
  desc "Turn a folder of SVG glyphs into TTF, OTF, WOFF, WOFF2, EOT and SVG fonts"
  homepage "https://github.com/CryptVenture/MyFonty"
  version "@VERSION@"
  license "MIT"

  on_macos do
    url "https://github.com/CryptVenture/MyFonty/releases/download/v@VERSION@/myfonty-@VERSION@-universal-apple-darwin.tar.gz"
    sha256 "@SHA_CLI_MAC@"
  end

  on_linux do
    on_intel do
      url "https://github.com/CryptVenture/MyFonty/releases/download/v@VERSION@/myfonty-@VERSION@-x86_64-unknown-linux-musl.tar.gz"
      sha256 "@SHA_CLI_LINUX_X64@"
    end
    on_arm do
      url "https://github.com/CryptVenture/MyFonty/releases/download/v@VERSION@/myfonty-@VERSION@-aarch64-unknown-linux-musl.tar.gz"
      sha256 "@SHA_CLI_LINUX_ARM64@"
    end
  end

  def install
    bin.install "myfonty"
    man1.install Dir["man/*.1"]
    bash_completion.install "completions/myfonty.bash" => "myfonty"
    zsh_completion.install "completions/_myfonty"
    fish_completion.install "completions/myfonty.fish"
    doc.install "LICENSE", "THIRD-PARTY-LICENSES.txt", "README.md"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/myfonty --version")
  end
end
