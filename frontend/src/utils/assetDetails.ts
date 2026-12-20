import type { ManagedNode } from "../types/models"

const billingLabels: Record<string, string> = {
  bidirectional: "入站 + 出站",
  unidirectional: "仅出站",
  max_direction: "入出取大",
}

const quantity = (value: number) => new Intl.NumberFormat("zh-CN", { maximumFractionDigits: 2 }).format(value)

export function assetFacts(node: ManagedNode) {
  const details = node.assetDetails
  const hardware = [
    details?.cpuCores ? `${quantity(details.cpuCores)} 核` : "",
    details?.memoryMB ? `${quantity(details.memoryMB)} MB 内存` : "",
    details?.diskGB ? `${quantity(details.diskGB)} GB 磁盘` : "",
  ].filter(Boolean).join(" / ")
  const quota = details?.quotaLabel || (node.monthlyQuotaGb ? `${quantity(node.monthlyQuotaGb)} GB / 月` : "流量待核")
  const bandwidth = node.portBandwidthMbps ? `${quantity(node.portBandwidthMbps)} Mbps` : "带宽待核"
  const billing = details?.billingLabel || billingLabels[node.trafficBillingMode] || "计费方向待核"
  const protocol = details?.serviceProtocol?.toUpperCase()
  const service = node.servicePort
    ? `${details?.serviceName || "业务"} ${protocol ? protocol + " " : ""}${node.servicePort}`
    : ""
  const ports = [`SSH TCP ${node.sshPort}`, service].filter(Boolean).join(" · ")
  const ipv4 = details?.ipv4 || (/^\d+\.\d+\.\d+\.\d+$/.test(node.host) ? node.host : "")
  const addresses = [
    { label: "连接地址", value: node.host !== ipv4 ? node.host : "" },
    { label: "IPv4", value: ipv4 },
    { label: "主机名", value: details?.hostname !== node.host ? details?.hostname : "" },
  ].filter((address) => address.value)
  return { hardware, quota, bandwidth, billing, ports, addresses }
}

export function assetTcpProbe(node: ManagedNode) {
  const useSsh = node.assetDetails?.serviceProtocol?.toUpperCase() === "UDP" || !node.servicePort
  return {
    port: useSsh ? node.sshPort : node.servicePort,
    label: useSsh ? "SSH TCP 测试" : "业务 TCP 测试",
  }
}
