class Tmtidy < Formula
  desc "Keep Time Machine lean by excluding build dirs, with decay-based cleanup"
  homepage "https://github.com/chris-str-cst/tmtidy"
  version "0.2.1"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/chris-str-cst/tmtidy/releases/download/v0.2.1/tmtidy-0.2.1-aarch64-apple-darwin.tar.gz"
      sha256 "6a003beb94e9e2700c0298d09fc08c76026c98936845c2ad050529a2b8a2549a"
    end
    on_intel do
      url "https://github.com/chris-str-cst/tmtidy/releases/download/v0.2.1/tmtidy-0.2.1-x86_64-apple-darwin.tar.gz"
      sha256 "6c1204441176eacbf8bfd2212896c9fc7ba3b8270ad4fb61ce43b61acb0d7f53"
    end
  end

  def install
    bin.install "tmtidy"
  end

  test do
    assert_match "tmtidy", shell_output("#{bin}/tmtidy --version")
  end
end
