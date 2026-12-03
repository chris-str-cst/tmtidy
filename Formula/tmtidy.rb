class Tmtidy < Formula
  desc "Keep Time Machine lean by excluding build dirs, with decay-based cleanup"
  homepage "https://github.com/chris-str-cst/tmtidy"
  version "0.2.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/chris-str-cst/tmtidy/releases/download/v0.2.0/tmtidy-0.2.0-aarch64-apple-darwin.tar.gz"
      sha256 "a7cb717a94e72c52e0e3eb99edeff2dd39b239d1a60a021078323557111d6ca4"
    end
    on_intel do
      url "https://github.com/chris-str-cst/tmtidy/releases/download/v0.2.0/tmtidy-0.2.0-x86_64-apple-darwin.tar.gz"
      sha256 "ddb353e0a429fb9dba80a39ff53af4fbd98cb6e06906128c6da75728c3496cf0"
    end
  end

  def install
    bin.install "tmtidy"
  end

  test do
    assert_match "tmtidy", shell_output("#{bin}/tmtidy --version")
  end
end
