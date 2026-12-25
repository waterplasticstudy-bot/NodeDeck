use super::*;

impl DemoState {
    pub fn mutate_node_inbound(
        &mut self,
        node_id: &str,
        req: InboundMutateInput,
    ) -> Result<Value, CoreError> {
        let node = self.node_mut(node_id)?;
        let inbounds = node.singbox["inbounds"]
            .as_array_mut()
            .ok_or_else(|| CoreError::validation("演示配置缺少入站"))?;
        match req.op.as_str() {
            "add" => {
                let proto = req
                    .proto
                    .as_deref()
                    .ok_or_else(|| CoreError::validation("请选择协议"))?;
                let spec = PROTOCOL_SPECS
                    .iter()
                    .find(|spec| spec.id == proto)
                    .ok_or_else(|| CoreError::validation("不支持的协议"))?;
                let tag = req.tag.as_deref().unwrap_or(spec.default_tag);
                let port = req.port.unwrap_or(spec.default_port);
                if tag.is_empty() || port == 0 || inbounds.iter().any(|row| row["tag"] == tag) {
                    return Err(CoreError::validation("入站标签须唯一且端口不能为零"));
                }
                let mut inbound = json!({
                    "tag":tag,"type":proto,"listenPort":port,
                    "sni":req.sni.as_deref().unwrap_or(spec.default_sni),
                    "usersDetail":[],"reality":proto=="vless"
                });
                if let Some(name) = req.username.as_deref() {
                    validate_name(name)?;
                    inbound["usersDetail"] = json!([{
                        "name":name,"username":name,"uuid":Uuid::new_v4().to_string(),
                        "password":req.password,"enabled":true
                    }]);
                }
                inbounds.push(inbound);
                if req.setup {
                    if node_id == MAIN_VPS_NODE_ID {
                        self.config.service_port = port;
                    } else if let Some(config) = self
                        .config
                        .nat_nodes
                        .iter_mut()
                        .find(|item| item.id == node_id)
                    {
                        config.service_port = port;
                    }
                }
            }
            "edit" => {
                let tag = req
                    .orig_tag
                    .as_deref()
                    .ok_or_else(|| CoreError::validation("缺少原入站标签"))?;
                let index = inbounds
                    .iter()
                    .position(|row| row["tag"] == tag)
                    .ok_or_else(|| CoreError::validation("未找到入站"))?;
                if let Some(next) = &req.tag {
                    if next.is_empty()
                        || inbounds
                            .iter()
                            .enumerate()
                            .any(|(i, row)| i != index && row["tag"] == *next)
                    {
                        return Err(CoreError::validation("入站标签须唯一"));
                    }
                }
                if req.port == Some(0) {
                    return Err(CoreError::validation("端口不能为零"));
                }
                if let Some(proto) = req.proto.as_deref() {
                    if !PROTOCOL_SPECS.iter().any(|spec| spec.id == proto) {
                        return Err(CoreError::validation("不支持的协议"));
                    }
                }
                let row = &mut inbounds[index];
                if let Some(tag) = req.tag {
                    row["tag"] = json!(tag);
                }
                if let Some(proto) = req.proto {
                    row["type"] = json!(proto);
                }
                if let Some(port) = req.port {
                    row["listenPort"] = json!(port);
                }
                if let Some(sni) = req.sni {
                    row["sni"] = json!(sni);
                }
                if let Some(method) = req.method {
                    row["method"] = json!(method);
                }
                if let Some(path) = req.ws_path {
                    row["wsPath"] = json!(path);
                }
                if let Some(host) = req.ws_host {
                    row["wsHost"] = json!(host);
                }
            }
            "delete" => {
                let tag = req
                    .tag
                    .as_deref()
                    .ok_or_else(|| CoreError::validation("缺少入站标签"))?;
                let old_len = inbounds.len();
                inbounds.retain(|row| row["tag"] != tag);
                if old_len == inbounds.len() {
                    return Err(CoreError::validation("未找到入站"));
                }
            }
            "upsert_user" | "delete_user" => {
                let tag = req
                    .tag
                    .as_deref()
                    .ok_or_else(|| CoreError::validation("缺少入站标签"))?;
                let name = req
                    .username
                    .as_deref()
                    .ok_or_else(|| CoreError::validation("缺少成员名"))?;
                validate_name(name)?;
                let row = inbounds
                    .iter_mut()
                    .find(|row| row["tag"] == tag)
                    .ok_or_else(|| CoreError::validation("未找到入站"))?;
                let users = row["usersDetail"]
                    .as_array_mut()
                    .ok_or_else(|| CoreError::validation("此入站没有成员列表"))?;
                let original = req.orig_name.as_deref().unwrap_or(name);
                if req.op == "delete_user" {
                    let previous = users.len();
                    users.retain(|user| user["name"] != name && user["username"] != name);
                    if users.len() == previous {
                        return Err(CoreError::validation("未找到成员"));
                    }
                } else {
                    if name != original && users.iter().any(|user| user["name"] == name) {
                        return Err(CoreError::validation("成员名已存在"));
                    }
                    if let Some(existing) = users
                        .iter_mut()
                        .find(|user| user["name"] == original || user["username"] == original)
                    {
                        existing["name"] = json!(name);
                        existing["username"] = json!(name);
                        if let Some(password) = req.password {
                            existing["password"] = json!(password);
                        }
                    } else {
                        users.push(json!({"name":name,"username":name,"password":req.password,
                            "uuid":Uuid::new_v4().to_string(),"enabled":true}));
                    }
                }
            }
            _ => return Err(CoreError::validation("不支持的演示入站操作")),
        }
        Ok(json!({"ok":true,"config":self.get_singbox_config(node_id)?}))
    }

    pub fn mutate_vps_user(
        &mut self,
        node_id: &str,
        op: &str,
        name: &str,
        uuid_opt: Option<&str>,
        flow: Option<&str>,
        new_name: Option<&str>,
    ) -> Result<Value, CoreError> {
        validate_name(name)?;
        if let Some(next_name) = new_name {
            validate_name(next_name)?;
        }
        if !matches!(op, "add" | "pause" | "resume" | "delete" | "edit") {
            return Err(CoreError::validation("不支持的成员操作"));
        }
        let inbounds = self.node_mut(node_id)?.singbox["inbounds"]
            .as_array_mut()
            .ok_or_else(|| CoreError::validation("演示配置缺少入站"))?;
        let found = inbounds.iter().any(|inbound| {
            inbound["usersDetail"].as_array().is_some_and(|users| {
                users.iter().any(|user| {
                    user["name"] == name || uuid_opt.is_some_and(|id| user["uuid"] == id)
                })
            })
        });
        let next_name = new_name.unwrap_or(name);
        let duplicate = inbounds.iter().any(|inbound| {
            inbound["usersDetail"]
                .as_array()
                .is_some_and(|users| users.iter().any(|user| user["name"] == next_name))
        });
        if (op == "add" || (op == "edit" && next_name != name)) && duplicate {
            return Err(CoreError::validation("成员名已存在"));
        }
        if op != "add" && !found {
            return Err(CoreError::validation("未找到成员"));
        }
        if op == "add" {
            let inbound = inbounds
                .iter_mut()
                .find(|row| row["type"] == "vless")
                .ok_or_else(|| CoreError::validation("请先新增 VLESS 入站"))?;
            inbound["usersDetail"].as_array_mut().ok_or_else(|| CoreError::validation("成员列表缺失"))?
                .push(json!({"name":name,"uuid":uuid_opt.map(str::to_string).unwrap_or_else(|| Uuid::new_v4().to_string()),"flow":flow.unwrap_or_default(),"enabled":true}));
        } else {
            for inbound in inbounds {
                if let Some(users) = inbound["usersDetail"].as_array_mut() {
                    if op == "delete" {
                        users.retain(|user| {
                            user["name"] != name && !uuid_opt.is_some_and(|id| user["uuid"] == id)
                        });
                    } else {
                        for user in users.iter_mut().filter(|user| {
                            user["name"] == name || uuid_opt.is_some_and(|id| user["uuid"] == id)
                        }) {
                            match op {
                                "pause" => user["enabled"] = json!(false),
                                "resume" => user["enabled"] = json!(true),
                                "edit" => {
                                    user["name"] = json!(next_name);
                                    if let Some(flow) = flow {
                                        user["flow"] = json!(flow);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        Ok(json!({"ok":true,"name":next_name}))
    }

    pub fn scan_all_nodes_users(&self) -> Result<Vec<NodeUsersScanResult>, CoreError> {
        use nodedeck_core::service::{finish_node_scan, scan_nodes};
        Ok(scan_nodes(&self.config)
            .into_iter()
            .map(|node| {
                let result = if node.host.trim().is_empty() {
                    Err(CoreError::validation("节点尚未配置主机地址"))
                } else {
                    self.get_singbox_config(&node.node_id)
                };
                finish_node_scan(node, result)
            })
            .collect())
    }

    pub fn get_mihomo_status(&self) -> Value {
        self.mihomo.clone()
    }

    pub fn set_mihomo_mode(&mut self, mode: &str) -> Result<Value, CoreError> {
        if !matches!(mode, "rule" | "global" | "direct") {
            return Err(CoreError::validation("无效 Mihomo 模式"));
        }
        self.mihomo["mode"] = json!(mode);
        Ok(json!({"ok":true,"mode":mode}))
    }

    pub fn select_mihomo_node(&mut self, group: &str, node: &str) -> Result<Value, CoreError> {
        let groups = self.mihomo["groups"]
            .as_array_mut()
            .ok_or_else(|| CoreError::validation("策略组缺失"))?;
        let selected = groups
            .iter_mut()
            .find(|value| value["name"] == group)
            .ok_or_else(|| CoreError::validation("未找到策略组"))?;
        if !selected["all"]
            .as_array()
            .is_some_and(|nodes| nodes.iter().any(|value| value["name"] == node))
        {
            return Err(CoreError::validation("节点不属于此策略组"));
        }
        selected["now"] = json!(node);
        Ok(json!({"ok":true,"group":group,"node":node}))
    }

    pub fn test_mihomo_delay(
        &mut self,
        node: &str,
        _test_url: Option<&str>,
        _timeout_ms: Option<u64>,
    ) -> Result<Value, CoreError> {
        let groups = self.mihomo["groups"]
            .as_array_mut()
            .ok_or_else(|| CoreError::validation("策略组缺失"))?;
        let mut found = false;
        for group in groups {
            if let Some(nodes) = group["all"].as_array_mut() {
                for entry in nodes.iter_mut().filter(|value| value["name"] == node) {
                    entry["delay"] = json!(DEMO_LATENCY_MS);
                    found = true;
                }
            }
        }
        if !found {
            return Err(CoreError::validation("未找到测速节点"));
        }
        Ok(json!({"ok":true,"name":node,"delay":DEMO_LATENCY_MS}))
    }

    pub fn test_mihomo_group_delay(
        &mut self,
        group: &str,
        _test_url: Option<&str>,
        _timeout_ms: Option<u64>,
    ) -> Result<Value, CoreError> {
        let groups = self.mihomo["groups"]
            .as_array_mut()
            .ok_or_else(|| CoreError::validation("策略组缺失"))?;
        let selected = groups
            .iter_mut()
            .find(|value| value["name"] == group)
            .ok_or_else(|| CoreError::validation("未找到策略组"))?;
        let nodes = selected["all"]
            .as_array_mut()
            .ok_or_else(|| CoreError::validation("组内节点缺失"))?;
        let mut delays = serde_json::Map::new();
        for node in nodes {
            node["delay"] = json!(DEMO_LATENCY_MS);
            if let Some(name) = node["name"].as_str() {
                delays.insert(name.into(), json!(DEMO_LATENCY_MS));
            }
        }
        Ok(json!({"ok":true,"group":group,"testedCount":delays.len(),"delays":delays}))
    }

    pub fn close_mihomo_conn(&mut self, conn_id: &str) -> Result<Value, CoreError> {
        remove_connection(&mut self.mihomo, conn_id)
    }

    pub fn probe_connectivity(&self) -> Value {
        json!({"ok":true,"results":nodedeck_domain::constants::CONNECTIVITY_PROBES.iter().map(|(id,name,url)| json!({"id":id,"name":name,"url":url,"ok":true,"status":200,"ms":DEMO_LATENCY_MS})).collect::<Vec<_>>()})
    }

    pub fn tcp_ping_host(&self, host: &str, port: u16) -> Result<Value, CoreError> {
        if host.trim().is_empty() || port == 0 {
            return Err(CoreError::validation("请补全主机与端口"));
        }
        Ok(
            json!({"ok":true,"reachable":true,"host":host,"port":port,"ms":DEMO_LATENCY_MS,"demo":true}),
        )
    }

    pub fn probe_hop_latency(
        &self,
        from_node_id: &str,
        to_node_id: &str,
    ) -> Result<Value, CoreError> {
        self.node_info(from_node_id)?;
        let target = self.node_info(to_node_id)?;
        Ok(
            json!({"ok":true,"host":target.host,"port":target.service_port,"avgMs":DEMO_LATENCY_MS,
                "samplesMs":vec![DEMO_LATENCY_MS;usize::from(nodedeck_domain::constants::HOP_PROBE_SAMPLE_COUNT)],
                "lossPct":0,"error":""}),
        )
    }

    pub fn open_account_browser(
        &mut self,
        profile_id: &str,
        url: &str,
    ) -> Result<Value, CoreError> {
        if profile_id.is_empty() {
            return Err(CoreError::validation("缺少账户 ID"));
        }
        nodedeck_core::accounts::validate_http_url(url)?;
        self.profiles.insert(profile_id.into(), url.into());
        Ok(json!({"ok":true,"mode":"demo","profileDir":format!("memory://profiles/{profile_id}")}))
    }

    pub fn clear_account_session(&mut self, profile_id: &str) -> Result<Value, CoreError> {
        self.profiles.remove(profile_id);
        Ok(json!({"ok":true,"profileId":profile_id}))
    }

    pub fn sync_subscription_traffic(
        &self,
        _sub_url: &str,
        _use_proxy: bool,
    ) -> Result<(TrafficSnapshot, bool), CoreError> {
        let snapshot = demo_config()
            .provider_accounts
            .into_iter()
            .find_map(|account| account.traffic_snapshot)
            .ok_or_else(|| CoreError::validation("演示订阅缺少流量快照"))?;
        Ok((snapshot, false))
    }

    pub fn preflight_setup_node(&self, node_id: &str) -> Result<PreflightReport, CoreError> {
        let node = self.node(node_id)?;
        Ok(PreflightReport {
            os: "Linux".into(),
            distro: "debian".into(),
            arch: "amd64".into(),
            init: "systemd".into(),
            singbox_path: "/usr/bin/sing-box".into(),
            singbox_version: DEMO_VERSION.into(),
            supports_anytls: true,
            wg_installed: true,
            wireguard_kernel: true,
            ssh_ports: vec![self.node_info(node_id)?.ssh_port],
            listeners: Vec::new(),
            ufw_status: "active".into(),
            config_path: DEFAULT_VPS_SINGBOX_CONFIG.into(),
            config_exists: node.singbox["installed"] == true,
        })
    }

    pub fn install_singbox_node(
        &mut self,
        node_id: &str,
        req: InstallSingboxRequest,
    ) -> Result<InstallReport, CoreError> {
        let node = self.node_mut(node_id)?;
        let skipped = node.singbox["installed"] == true && !req.upgrade;
        node.singbox["installed"] = json!(true);
        node.singbox["version"] = json!(DEMO_VERSION);
        node.overview["installed"] = json!(true);
        node.overview["service"]["status"] = json!("active");
        node.logs
            .push("Demo official installation completed".into());
        Ok(InstallReport {
            skipped,
            version: DEMO_VERSION.into(),
            message: "演示安装完成".into(),
            config_path: DEFAULT_VPS_SINGBOX_CONFIG.into(),
        })
    }

    pub fn verify_domain_dns(
        &self,
        domain: &str,
        expected_ip: &str,
        _require_gray_cloud: bool,
        check_ports: &[u16],
    ) -> Result<DnsVerifyReport, CoreError> {
        if domain.is_empty() {
            return Err(CoreError::validation("缺少域名"));
        }
        let ip = expected_ip
            .parse()
            .map_err(|_| CoreError::validation("目标 IP 无效"))?;
        Ok(DnsVerifyReport {
            ips: vec![ip],
            matches: true,
            cloudflare: false,
            warning: String::new(),
            ports: check_ports
                .iter()
                .map(|port| PortResult {
                    port: *port,
                    reachable: *port > 0,
                    latency_ms: Some(DEMO_LATENCY_MS),
                })
                .collect(),
        })
    }

    pub fn probe_ssh_quick_fill(&self, target: &SshTarget) -> Result<Value, CoreError> {
        Ok(
            json!({"ok":true,"name":target.node_id,"host":target.host,"sshPort":target.ssh_port,"sshUser":target.user,"os":"Linux","demo":true}),
        )
    }

    pub fn launch_ssh_wizard(&mut self, target: &SshTarget) -> Result<Value, CoreError> {
        self.profiles
            .insert(format!("ssh:{}", target.node_id), target.host.clone());
        Ok(
            json!({"ok":true,"host":target.host,"keyPath":"memory://ssh/demo-key","pubKey":"demo-public-key","demo":true}),
        )
    }

    pub fn open_remote_panel(&mut self, node_id: &str) -> Result<TunnelInfo, CoreError> {
        let node = self.node_info(node_id)?;
        self.panels.insert(node_id.into());
        Ok(TunnelInfo {
            node_id: node_id.into(),
            node_name: node.name,
            local_port: DEFAULT_CLASH_API_PORT,
            remote_port: DEFAULT_CLASH_API_PORT,
        })
    }

    pub fn poll_remote_panel(
        &self,
        node_id: &str,
        include_rules: bool,
    ) -> Result<Value, CoreError> {
        if !self.panels.contains(node_id) {
            return Err(CoreError::validation("演示面板尚未启动"));
        }
        let node = self.node(node_id)?;
        Ok(
            json!({"ok":true,"nodeId":node_id,"nodeName":self.node_info(node_id)?.name,
                "localPort":DEFAULT_CLASH_API_PORT,"remotePort":DEFAULT_CLASH_API_PORT,"version":{"version":DEMO_VERSION},
                "connections":{"connections":node.audit["connections"],"uploadTotal":node.audit["uploadTotal"],"downloadTotal":node.audit["downloadTotal"]},
                "rules":if include_rules {json!({"rules":node.singbox["routeRules"]})} else {Value::Null}}),
        )
    }

    pub fn close_remote_panel(&mut self, node_id: &str) {
        self.panels.remove(node_id);
    }

    pub fn save_export_file(
        &mut self,
        filename: &str,
        content: &str,
    ) -> Result<PathBuf, CoreError> {
        nodedeck_domain::client_export::validate_export_filename(filename)?;
        self.exports.insert(filename.into(), content.into());
        Ok(PathBuf::from(format!("{DEMO_EXPORT_ROOT}/{filename}")))
    }

    pub fn save_export_presets(&mut self, presets: Vec<nodedeck_domain::model::ExportPresetConfig>) -> Result<AppConfig, CoreError> {
        self.config.export_presets = presets;
        Ok(self.config.clone())
    }
    pub fn save_export_batch(
        &mut self,
        items: Vec<nodedeck_domain::client_export::ExportBatchItem>,
    ) -> Result<Vec<nodedeck_domain::client_export::ExportBatchResult>, CoreError> {
        Ok(nodedeck_domain::client_export::save_export_batch(items, |name, content| {
            self.save_export_file(name, content)
        }))
    }

    pub fn open_export_folder(&self) -> Result<(), CoreError> {
        Ok(())
    }

    pub fn open_pty(
        &mut self,
        node_id: &str,
        cols: u16,
        rows: u16,
    ) -> Result<(PtySessionInfo, Vec<PtyEvent>), CoreError> {
        if cols == 0 || rows == 0 {
            return Err(CoreError::validation("终端尺寸不能为零"));
        }
        let node = self.node_info(node_id)?;
        let session_id = Uuid::new_v4().to_string();
        self.terminals.insert(
            session_id.clone(),
            DemoTerminal {
                node_id: node_id.into(),
                cols,
                rows,
                input: String::new(),
            },
        );
        let info = PtySessionInfo {
            session_id: session_id.clone(),
            node_id: node_id.into(),
            node_name: node.name,
            host: node.host,
            port: node.ssh_port,
        };
        Ok((
            info,
            vec![PtyEvent::Data {
                session_id,
                bytes: DEMO_TERMINAL_GREETING.as_bytes().to_vec(),
            }],
        ))
    }

    pub fn write_pty(
        &mut self,
        session_id: &str,
        bytes: &[u8],
    ) -> Result<Vec<PtyEvent>, CoreError> {
        if bytes.len() > PTY_COALESCE_MAX_BYTES {
            return Err(CoreError::validation("终端输入超过单帧上限"));
        }
        let terminal = self
            .terminals
            .get_mut(session_id)
            .ok_or_else(|| CoreError::validation("演示终端已关闭"))?;
        let text =
            std::str::from_utf8(bytes).map_err(|_| CoreError::validation("终端输入须为 UTF-8"))?;
        terminal.input.push_str(text);
        if terminal.input.len() > PTY_COALESCE_MAX_BYTES {
            terminal.input.clear();
            return Err(CoreError::validation("终端命令超过输入上限"));
        }
        let mut output = text.to_string();
        let mut exit = false;
        while let Some(end) = terminal.input.find(['\r', '\n']) {
            let command = terminal.input[..end].trim().to_string();
            terminal.input.drain(..=end);
            if command.is_empty() {
                continue;
            }
            if command == "exit" {
                exit = true;
                break;
            }
            let result = match command.as_str() {
                "whoami" => "demo".to_string(),
                "hostname" => terminal.node_id.clone(),
                "stty size" => format!("{} {}", terminal.rows, terminal.cols),
                "pwd" => "/demo".into(),
                "clear" => "\u{1b}[2J\u{1b}[H".into(),
                "sing-box version" => format!("sing-box version {DEMO_VERSION}"),
                _ => command
                    .strip_prefix("echo ")
                    .unwrap_or(DEMO_TERMINAL_UNSUPPORTED)
                    .to_string(),
            };
            output.push_str(&format!("\r\n{result}\r\n$ "));
        }
        let mut events = vec![PtyEvent::Data {
            session_id: session_id.into(),
            bytes: output.into_bytes(),
        }];
        if exit {
            self.terminals.remove(session_id);
            events.push(PtyEvent::Exit {
                session_id: session_id.into(),
            });
        }
        Ok(events)
    }

    pub fn resize_pty(&mut self, session_id: &str, cols: u16, rows: u16) -> Result<(), CoreError> {
        if cols == 0 || rows == 0 {
            return Err(CoreError::validation("终端尺寸不能为零"));
        }
        let terminal = self
            .terminals
            .get_mut(session_id)
            .ok_or_else(|| CoreError::validation("演示终端已关闭"))?;
        terminal.cols = cols;
        terminal.rows = rows;
        Ok(())
    }

    pub fn kill_pty(&mut self, session_id: &str) -> Result<Vec<PtyEvent>, CoreError> {
        self.terminals
            .remove(session_id)
            .ok_or_else(|| CoreError::validation("演示终端已关闭"))?;
        Ok(vec![PtyEvent::Exit {
            session_id: session_id.into(),
        }])
    }

    pub fn sync_node_cycle_traffic(
        &mut self,
        input: CycleTrafficSyncInput,
    ) -> Result<CycleTrafficSyncResult, CoreError> {
        let tz_offset = input.validate()?;
        if input.node_id != MAIN_VPS_NODE_ID
            && self
                .config
                .nat_nodes
                .iter()
                .any(|n| n.id == input.node_id && n.node_role != "vps")
        {
            return Err(CoreError::new(
                "UNSUPPORTED_OPERATION",
                "当前节点使用 Alpine/无 Python 适配器，暂不支持远端 v3 账期流量校准",
                None,
            ));
        }
        let node = self.node_mut(&input.node_id)?;
        let existing = node.overview["network"]["monthlyBilled"].clone();
        let prev_rx = existing["rxBytes"].as_u64().unwrap_or(0);
        let prev_tx = existing["txBytes"].as_u64().unwrap_or(0);
        let has_cal = input.rx_bytes.is_some() && input.tx_bytes.is_some();
        let rx_bytes = input.rx_bytes.unwrap_or(prev_rx);
        let tx_bytes = input.tx_bytes.unwrap_or(prev_tx);
        let now_sec = now_ms() / 1000;
        let cycle_start = format!("2026-12-{:02}", input.reset_day.min(28));
        let calibrated_at = if has_cal {
            Some(now_sec)
        } else {
            existing["calibratedAt"].as_u64()
        };
        node.overview["network"]["monthlyBilled"] = json!({
            "rxBytes": rx_bytes,
            "txBytes": tx_bytes,
            "cycleStart": cycle_start,
            "resetDay": input.reset_day,
            "tzOffsetMin": tz_offset,
            "calibratedAt": calibrated_at,
            "source": "v3_cycle",
        });
        Ok(CycleTrafficSyncResult {
            ok: true,
            applied: true,
            cycle_start,
            reset_day: input.reset_day,
            rx_bytes,
            tx_bytes,
            calibrated_at,
            message: if has_cal {
                "已同步远端账期流量基线".into()
            } else {
                "已同步远端账单重置日".into()
            },
        })
    }

    pub fn inspect_server_tuning_node(
        &self,
        node_id: &str,
        role: Option<String>,
    ) -> Result<ServerTuningInspection, CoreError> {
        let pool = normalize_node_pool(&self.config);
        let managed = pool
            .iter()
            .find(|n| n.id == node_id)
            .ok_or_else(|| CoreError::validation("未找到目标节点"))?;
        if managed.node_role != "vps" || nodedeck_domain::node_pool::is_monitor_only(managed) {
            return Err(CoreError::new(
                "UNSUPPORTED_OPERATION",
                "演示节点为非 systemd VPS 或只监测模式，暂不支持服务端基线调优",
                None,
            ));
        }
        let resolved_role = role
            .as_deref()
            .map(str::trim)
            .filter(|s| matches!(*s, "front" | "landing" | "standalone"))
            .map(str::to_string)
            .unwrap_or_else(|| match managed.topology_role.as_str() {
                "front" => "front".into(),
                "landing" => "landing".into(),
                _ => "standalone".into(),
            });
        let applied = self
            .nodes
            .get(node_id)
            .is_some_and(|node| node.tuning_applied);
        let st = |ok_if_applied: bool| {
            if applied && ok_if_applied {
                "ok".to_string()
            } else {
                "drifted".to_string()
            }
        };
        Ok(ServerTuningInspection {
            supported: true,
            unsupported_reason: String::new(),
            role: resolved_role.clone(),
            iface: "eth0".into(),
            mem_total_mib: 1024,
            mem_tier: "small".into(),
            singbox_version: format!("sing-box version {DEMO_VERSION}"),
            has_global_ipv6: resolved_role != "front",
            ipv6_mac_leak: !applied && resolved_role != "front",
            networkd_version: 257,
            can_apply_ipv6_privacy_token: resolved_role != "front",
            can_disable_link_local_ipv6: resolved_role == "front",
            items: vec![
                ServerTuningItem {
                    id: "sysctl".into(),
                    label: "内核网络参数".into(),
                    status: st(true),
                    detail: if applied {
                        "metrics_save=1 mss_floor=1280 reorder=10 budget=8000".into()
                    } else {
                        "metrics_save=0 mss_floor=48 reorder=3 budget=2000".into()
                    },
                },
                ServerTuningItem {
                    id: "nic_queue".into(),
                    label: "网卡队列与初始窗口".into(),
                    status: st(true),
                    detail: if applied {
                        "eth0: fq 已启用 / initcwnd 已生效".into()
                    } else {
                        "eth0: fq 已启用 / 默认窗口".into()
                    },
                },
                ServerTuningItem {
                    id: "service_perf".into(),
                    label: "sing-box 性能与内存限额".into(),
                    status: st(true),
                    detail: "目标 GOGC=200 / Nice=-5 / 内存档 small (192M/288M)".into(),
                },
                ServerTuningItem {
                    id: "journald".into(),
                    label: "系统日志体积限额".into(),
                    status: st(true),
                    detail: if applied {
                        "已配置 SystemMaxUse 限额".into()
                    } else {
                        "未配置 journald 体积上限".into()
                    },
                },
                ServerTuningItem {
                    id: "singbox_baseline".into(),
                    label: "sing-box 双栈 / DNS / SSRF / TFO".into(),
                    status: st(true),
                    detail: if applied {
                        "prefer_ipv4 双栈、加密 DNS、SSRF 拦截与入站 TFO 均已达标".into()
                    } else {
                        "存在未对齐项（SSRF 拦截 / 入站 TFO）".into()
                    },
                },
                ServerTuningItem {
                    id: "ipv6_privacy".into(),
                    label: "IPv6 隐私与链路卫生".into(),
                    status: st(true),
                    detail: if applied {
                        "公网 IPv6 无虚拟 MAC 泄露特征".into()
                    } else {
                        "检测到 SLAAC EUI-64 虚拟 MAC 特征（ff:fe）".into()
                    },
                },
            ],
            latest_backup_dir: if applied {
                "/var/lib/nodedeck/tuning-backups/demo-20261225".into()
            } else {
                String::new()
            },
        })
    }

    pub fn apply_server_tuning_node(
        &mut self,
        node_id: &str,
        req: ServerTuningApplyRequest,
    ) -> Result<ServerTuningApplyResult, CoreError> {
        let _ = self.inspect_server_tuning_node(node_id, req.role.clone())?;
        self.node_mut(node_id)?.tuning_applied = true;
        let inspection = self.inspect_server_tuning_node(node_id, req.role)?;
        let mut applied = vec![
            "sysctl".into(),
            "nic_queue".into(),
            "service_perf".into(),
            "journald".into(),
            "singbox_baseline".into(),
        ];
        if req.enable_ipv6_privacy_token {
            applied.push("ipv6_privacy_token".into());
        }
        if req.disable_link_local_ipv6 {
            applied.push("disable_link_local_v6".into());
        }
        Ok(ServerTuningApplyResult {
            ok: true,
            backup_dir: "/var/lib/nodedeck/tuning-backups/demo-20261225".into(),
            restore_script: "/var/lib/nodedeck/tuning-backups/demo-20261225/RESTORE.sh".into(),
            applied,
            notes: Vec::new(),
            inspection,
        })
    }
}

fn validate_name(name: &str) -> Result<(), CoreError> {
    if MEMBER_NAME.is_match(name) {
        Ok(())
    } else {
        Err(CoreError::validation(
            "成员名仅允许 1–24 位中英文、数字、下划线或短横线",
        ))
    }
}
