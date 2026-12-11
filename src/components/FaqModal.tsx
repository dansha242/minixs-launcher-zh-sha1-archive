import { useState } from "react";
import { ExternalLink, HelpCircle, X } from "lucide-react";

type FaqTab = "basics" | "fixes";

interface FaqModalProps {
  onOpenExternalUrl: (url: string) => void;
  onClose: () => void;
}

const PLAYABILITY_URL = "https://playability.minixs.dev";

export function FaqModal({ onOpenExternalUrl, onClose }: FaqModalProps) {
  const [tab, setTab] = useState<FaqTab>("basics");

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-labelledby="faq-modal-title"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-dialog whats-new-modal" style={{ maxWidth: 620 }}>
        <div className="modal-header-row">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <HelpCircle size={17} strokeWidth={1.75} style={{ color: "var(--accent)" }} />
            <h2 id="faq-modal-title" className="modal-title" style={{ margin: 0 }}>
              常见问题与修复
            </h2>
          </div>
          <button
            type="button"
            className="icon-btn"
            onClick={onClose}
            title="关闭"
            aria-label="关闭常见问题"
          >
            <X size={16} strokeWidth={1.75} />
          </button>
        </div>

        <div className="whats-new-tabs" role="tablist" aria-label="常见问题分类">
          <button
            type="button"
            role="tab"
            aria-selected={tab === "basics"}
            className={`whats-new-tab ${tab === "basics" ? "active" : ""}`}
            onClick={() => setTab("basics")}
          >
            <span>性能与设置</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === "fixes"}
            className={`whats-new-tab ${tab === "fixes" ? "active" : ""}`}
            onClick={() => setTab("fixes")}
          >
            <span>常见修复与模组</span>
          </button>
        </div>

        {tab === "basics" ? (
          <div className="whats-new-body" style={{ maxHeight: "58vh", overflowY: "auto" }}>
            <div className="whats-new-meta-row">
              <span className="whats-new-ver mono">MiniXS v2.1+ 快速指南</span>
              <button
                type="button"
                className="whats-new-ext-link"
                onClick={() => onOpenExternalUrl(PLAYABILITY_URL)}
              >
                <span>playability.minixs.dev</span>
                <ExternalLink size={12} strokeWidth={1.75} />
              </button>
            </div>

            <ul className="whats-new-list">
              <li>
                <strong>首次启动的着色器与缓存位置：</strong> MiniXS v2.0+ 会根据需要自动编译
                GPU 管线，并缓存到{" "}
                <span className="mono">%LOCALAPPDATA%\larp\cache</span>（其中{" "}
                <span className="mono">warm-manifest-v1.bin</span> 位于{" "}
                <span className="mono">pipelines\blobs-*</span> 下）。新版本第一次启动时出现约
                2–3 分钟的短暂卡顿属于正常现象；之后通常几秒内即可启动。
              </li>
              <li>
                <strong>8 GB 与 12+ GB 显存及流送预算：</strong> 在 MiniXS v2.1+ 中，请始终将
                <strong>流送预算</strong>设为<strong>自动</strong>。MiniXS 会通过内置 DXGI
                智能内存调节器平滑调整纹理流送；显存尚有余量时硬编码{" "}
                <span className="mono">2000 MB</span> 反而可能导致纹理模糊。6–8 GB
                显卡建议使用 <strong>Series S</strong> / 1080p 并关闭 RT；12 GB 以上显卡可使用{" "}
                <strong>Series X</strong> 1440p/原生分辨率并开启硬件 RT。
              </li>
              <li>
                <strong>RT 开/关与帧生成：</strong> 硬件 RT（
                <span className="mono">LARP_HW_RT=1</span>）会增加约 1–1.5 GB 显存开销。NVIDIA
                DLSS / DLSS 帧生成需要在“安装配置”选项卡中安装{" "}
                <strong>NVIDIA DLSS 与帧生成 SDK</strong>（RTX 40/50 支持 DLSS FG；RTX 20/30
                会自动回退到 <span className="mono">--fg-type auto</span> / FSR 3）。AMD{" "}
                <strong>RX 9000（RDNA 4）</strong>及 RDNA 2/3 显卡可以使用{" "}
                <strong>FSR 3.1</strong> 超分与帧生成（不要将 720p 与 FSR 组合使用）。
              </li>
            </ul>
          </div>
        ) : (
          <div className="whats-new-body" style={{ maxHeight: "58vh", overflowY: "auto" }}>
            <div className="whats-new-meta-row">
              <span className="whats-new-ver mono">故障排查与社区</span>
              <button
                type="button"
                className="whats-new-ext-link"
                onClick={() => onOpenExternalUrl(PLAYABILITY_URL)}
              >
                <span>查看 GPU 可玩性百分比</span>
                <ExternalLink size={12} strokeWidth={1.75} />
              </button>
            </div>

            <ul className="whats-new-list">
              <li>
                <strong>MiniXS.exe 旁残留的 <span className="mono">d3d12.dll</span>：</strong>{" "}
                如果启动立即失败或提示 Agility SDK 错误，请删除手动放在 MiniXS.exe 旁的{" "}
                <span className="mono">d3d12.dll</span> / <span className="mono">D3D12Core.dll</span>{" "}
                并点击<strong>“安装 / 修复 D3D12 Agility SDK”</strong>（位于“安装配置”选项卡）。
              </li>
              <li>
                <strong>“无法写入日志”错误：</strong> 请确认 Windows 受控文件夹访问或防病毒软件
                没有阻止{" "}
                <span className="mono">%LOCALAPPDATA%\larp\logs</span> 或{" "}
                <span className="mono">%LOCALAPPDATA%\victory\logs</span>，并避免将启动器放在受保护的{" "}
                <span className="mono">Program Files</span> 文件夹中。
              </li>
              <li>
                <strong>NVIDIA 0x887A0005 / 驱动缓存问题：</strong> 更新到 NVIDIA{" "}
                <strong>621.47+</strong>（或最新 Game Ready 驱动），在“安装配置”中应用
                <strong>“着色器堆修复（管理员）”</strong>。如果更新驱动后仍然崩溃，请清理{" "}
                <span className="mono">%LOCALAPPDATA%\NVIDIA\DXCache</span>。
              </li>
              <li>
                <strong>模组（<span className="mono">.dll</span> / <span className="mono">.asi</span>）与测试中心：</strong>{" "}
                MiniXS v2.1+ 会从顶层<strong>“模组”</strong>选项卡加载原生{" "}
                <span className="mono">.dll</span> 和 <span className="mono">.asi</span>
                （运行 PortWatch Lab 时会通过 <span className="mono">LARP_NO_MODS=1</span>
                自动跳过模组）。已获批准的测试人员可在<strong>“QA 与反馈”</strong>中自动领取{" "}
                <span className="mono">mxs_t_...</span> 密钥。
              </li>
            </ul>
          </div>
        )}

        <div className="modal-actions-row">
          <button
            type="button"
            className="btn"
            onClick={() => onOpenExternalUrl(PLAYABILITY_URL)}
          >
            <ExternalLink size={13} />
            <span>打开 playability.minixs.dev</span>
          </button>
          <button type="button" className="btn btn-primary" onClick={onClose}>
            知道了
          </button>
        </div>
      </div>
    </div>
  );
}
