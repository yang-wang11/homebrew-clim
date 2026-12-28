class Clim < Formula
  desc "Manage isolated personal command-line tools"
  homepage "https://github.com/yang-wang11/homebrew-clim"
  url "https://github.com/yang-wang11/homebrew-clim/archive/refs/tags/v0.2.0.tar.gz"
  version "0.2.0"
  sha256 "6fc89b05ea62bd55b4d8784cc0efdced301b2714751cedb130b7bb9a7ded4ceb"
  revision 1
  head "https://github.com/yang-wang11/homebrew-clim.git", branch: "main"

  depends_on :macos
  depends_on "rust" => :build

  def fetch
    system "cargo", "fetch", *std_cargo_fetch_args
  end

  def install
    system "cargo", "install", *std_cargo_args
  end

  test do
    assert_match "clim", shell_output("#{bin}/clim --version")
    root = testpath/"cli"
    system bin/"clim", "--root", root, "setup", "binary"
    assert_path_exists root/"tools.yaml"
    assert_match "[]", shell_output("#{bin}/clim --root #{root} list --json")
    assert_match '"tools":[]', shell_output("#{bin}/clim --root #{root} install --list --json")
    system bin/"clim", "--root", root, "setup", "bash", "--dry-run"
    refute_path_exists root/"environments.yaml"
  end
end
