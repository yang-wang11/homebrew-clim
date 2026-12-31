class Clim < Formula
  desc "Manage isolated personal command-line tools"
  homepage "https://github.com/yang-wang11/homebrew-clim"
  url "https://github.com/yang-wang11/homebrew-clim/archive/refs/tags/v0.3.0.tar.gz"
  version "0.3.0"
  sha256 "434c14d9d2882a97de0dd0777972b0f8746b0d16754eb016160ac9ffb6cd0dd1"
  license "MIT"
  head "https://github.com/yang-wang11/homebrew-clim.git", branch: "main"

  bottle do
    root_url "https://github.com/yang-wang11/homebrew-clim/releases/download/v0.3.0"
    sha256 cellar: :any_skip_relocation, arm64_tahoe:   "37742d8c3ad8e2323b24933536bafe626c6a014eaddf4d2fd81628210860a475"
    sha256 cellar: :any_skip_relocation, arm64_sequoia: "0975f9fe91a265c22c695b4d7d59d9c57b7a1027b2b2e514ac107b5fd725af1c"
  end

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
