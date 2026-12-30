use super::*;
mod instances;
use rust_decimal::Decimal;
use std::str::FromStr;

use eng_bim::{AssemblyMate, MateKind,AxisMate};
use eng_constraints::{SpatialBasis,spatial_pair,axis_mate_check};
trait MateLabels {
    const ALL: [MateKind; 4];
    fn label(self) -> &'static str;
}
impl MateLabels for MateKind {
    const ALL: [MateKind; 4] = [
        MateKind::Coincident,
        MateKind::Parallel,
        MateKind::Concentric,
        MateKind::Distance,
    ];

    fn label(self) -> &'static str {
        match self {
            MateKind::Coincident => "重合 / 贴合 (Coincident)",
            MateKind::Parallel => "平行 (Parallel)",
            MateKind::Concentric => "同心 (Concentric)",
            MateKind::Distance => "最小净距 (Distance)",
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct AssemblyState {
    pub(super) draft_kind: MateKind,
    pub(super) instances:instances::InstanceState,
    partner: Option<Uuid>,
    face: usize,
    offset: String,
    preview: Option<Move>,
    connect:bool,
    pub(super) draft_distance_mm: String,
}

impl Default for AssemblyState {
    fn default() -> Self {
        Self {
            draft_kind: MateKind::Coincident,
            instances:Default::default(),
            partner: None,
            face: 0,
            offset: "0".into(),
            preview: None,connect:false,
            draft_distance_mm: "800".into(),
        }
    }
}

impl AssemblyState {
    pub(crate) fn has_pending_edit(&self)->bool{self.preview.is_some()}
    pub(super) fn add_mate(
        mates: &mut Vec<AssemblyMate>,
        a: &EngineeringEntity,
        b: &EngineeringEntity,
        kind: MateKind,
        dist_raw: &str,
    ) -> Result<String, String> {
        if a.id == b.id {
            return Err("不能将构件与自身建立配合".into());
        }
        if mates.iter().any(|m| {
            m.kind == kind
                && ((m.entity_a_id == a.id && m.entity_b_id == b.id)
                    || (m.entity_a_id == b.id && m.entity_b_id == a.id))
        }) {
            return Err("这两个构件已有同类配合，请删除旧配合再修改".into());
        }
        let distance_mm = if kind == MateKind::Distance {
            let d = Decimal::from_str(dist_raw.trim())
                .map_err(|_| format!("净距必须为精确十进制毫米值: '{dist_raw}'"))?;
            if d < Decimal::ZERO {
                return Err("净距不能为负数".into());
            }
            Some(d)
        } else {
            None
        };
        let msg = format!("已添加配合 [{}]: {} ↔ {}", kind.label(), a.name, b.name);
        mates.push(AssemblyMate {
            entity_a_id: a.id,
            entity_a_name: a.name.clone(),
            entity_b_id: b.id,
            entity_b_name: b.name.clone(),
            kind,
            distance_mm,
            suppressed: false,axis:None,
        });
        Ok(msg)
    }
}

impl EngCraftDesktopApp {
    pub(super) fn assembly_ribbon(&mut self, ui: &mut Ui) {
        if self.instance_mode(){
            if sw_ribbon_btn(ui,SwIcon::AssemblyMates,"实例装配",true).clicked(){self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;}
            if sw_ribbon_btn(ui,SwIcon::InsertComponent,"源构件空间",false).clicked(){if self.instance_pattern_pending(){self.notify("先取消或确认阵列/镜像",true);}else{self.assembly_state.instances.mode=false;self.vp.fit_next=true;}}
            if sw_ribbon_btn(ui,SwIcon::LinearPattern,"线性阵列",false).clicked(){self.linear_pattern_selected();}
            if sw_ribbon_btn(ui,SwIcon::MirrorFeature,"镜像零件",false).clicked(){self.mirror_selected();}
            if sw_ribbon_btn(ui,SwIcon::ExportArrow,"导出实例",false).clicked(){self.export_instances();}
            if sw_ribbon_btn(ui,SwIcon::FeaStress,"刷新检查",false).clicked(){self.left_pane_visible=true;self.left_tab=LeftTab::PropertyMgr;self.refresh_document();}
            if sw_ribbon_btn(ui,SwIcon::ExplodedView,"爆炸视图",self.vp.exploded_view).clicked(){self.vp.exploded_view=!self.vp.exploded_view;}
            if sw_ribbon_btn(ui,SwIcon::SectionCut,"剖面检查",self.vp.section_view_enabled).clicked(){self.vp.section_view_enabled=!self.vp.section_view_enabled;}
            if sw_ribbon_btn(ui,SwIcon::RefPlane,"基准面",self.vp.show_ref_planes).clicked(){self.vp.show_ref_planes=!self.vp.show_ref_planes;}
            return;
        }

        let demo_fly = self.demo_flyout_id.clone();
        let is_demo = |id: &str| demo_fly.as_deref() == Some(id);

        sw_ribbon_flyout_btn(
            ui,
            "fly_asm_ins",
            SwIcon::InsertComponent,
            "插入部件",
            false,
            is_demo("asm_ins"),
            |ui| {
                if ui.button(crate::localize::tr(ui.ctx(),"插入模块化水泵撬块 (MEP Skid)")).clicked() {
                    self.spawn_industry_preset("mfg_pump_skid");
                }
                if ui.button(crate::localize::tr(ui.ctx(),"插入 DN200 管道组件 (SS316L)")).clicked() {
                    self.create_swept_pipe_feature();
                }
                if ui.button(crate::localize::tr(ui.ctx(),"插入 Ø1400 缓冲罐 (Revolved)")).clicked() {
                    self.create_revolved_tank_feature();
                }
                if ui.button(crate::localize::tr(ui.ctx(),"新建草图拉伸零件...")).clicked() {
                    self.switch_module(ModuleId::Sketch);
                }
            },
        );
        sw_ribbon_flyout_btn(
            ui,
            "fly_asm_mate",
            SwIcon::AssemblyMates,
            "配合",
            false,
            is_demo("asm_mate"),
            |ui| {
                ui.label(
                    RichText::new(crate::localize::tr(ui.ctx(),"SOLIDWORKS 装配配合 (Mates)"))
                        .strong()
                        .size(11.0)
                        .color(SW_BLUE),
                );
                ui.separator();
                for k in MateKind::ALL {
                    if ui
                        .selectable_label(self.assembly_state.draft_kind == k, crate::localize::tr(ui.ctx(),k.label()))
                        .clicked()
                    {
                        self.assembly_state.draft_kind = k;
                        self.left_pane_visible = true;
                        self.left_tab = LeftTab::PropertyMgr;
                        self.notify(format!("配合模式: {}", k.label()), false);
                    }
                }
            },
        );
        if sw_ribbon_btn(ui, SwIcon::LinearPattern, "线性阵列", false).clicked() {
            self.linear_pattern_selected();
        }
        if sw_ribbon_btn(ui, SwIcon::MirrorFeature, "镜像零件", false).clicked() {
            self.mirror_selected();
        }
        ui.separator();
        if sw_ribbon_btn(
            ui,
            SwIcon::FeaStress,
            "干涉检查",
            self.drawer_open && self.drawer_mode == DrawerMode::Assembly,
        )
        .clicked()
        {
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.drawer_open = true;
            self.drawer_mode = DrawerMode::Assembly;
            self.refresh_document();
            let hard = self
                .constraints
                .clashes
                .iter()
                .filter(|c| c.severity == "HARD_CLASH")
                .count();
            self.notify(
                format!("干涉检查完成: {hard} 对同时存在的实体干涉或未证实包围盒候选"),
                hard > 0,
            );
        }
        if sw_ribbon_btn(ui, SwIcon::ClearanceCheck, "间隙验证", false).clicked() {
            self.measure_clearance();
        }
        sw_ribbon_flyout_btn(
            ui,
            "fly_asm_exp",
            SwIcon::ExplodedView,
            "爆炸视图",
            self.vp.exploded_view,
            is_demo("asm_exp"),
            |ui| {
                if ui.button(crate::localize::tr(ui.ctx(),"展开爆炸视图 (含蓝色爆炸路径线)")).clicked() {
                    self.vp.exploded_view = true;
                }
                if ui.button(crate::localize::tr(ui.ctx(),"解除爆炸 (恢复原位装配)")).clicked() {
                    self.vp.exploded_view = false;
                }
            },
        );
        if sw_ribbon_btn(
            ui,
            SwIcon::SectionCut,
            "剖面检查",
            self.vp.section_view_enabled,
        )
        .clicked()
        {
            self.vp.section_view_enabled = !self.vp.section_view_enabled;
        }
        if sw_ribbon_btn(ui, SwIcon::RefPlane, "基准面", self.vp.show_ref_planes).clicked() {
            self.vp.show_ref_planes = !self.vp.show_ref_planes;
        }
        ui.separator();
        if sw_ribbon_btn(ui, SwIcon::QtoMeasure, "DfMA 40ft", false).clicked() {
            self.left_pane_visible = true;
            self.left_tab = LeftTab::PropertyMgr;
            self.drawer_open = true;
            self.drawer_mode = DrawerMode::Assembly;
            self.dfma_report();
        }
        if sw_ribbon_btn(ui, SwIcon::BenchmarkGauge, "装配评估", false).clicked() {
            self.drawer_open = true;
            self.drawer_mode = DrawerMode::Assembly;
            self.notify(
                format!(
                    "装配评估: {} 个构件，{} 条配合，{} 对干涉/候选",
                    self.doc.entities.len(),
                    self.doc.mates.len(),
                    self.constraints.clashes.len()
                ),
                false,
            );
        }
        if sw_ribbon_btn(ui, SwIcon::RebuildTrafficLight, "刷新装配", false).clicked() {
            self.refresh_document();
            self.run_review();
        }
    }

    pub(super) fn assembly_panel(&mut self, ui: &mut Ui) {
        let was=self.assembly_state.instances.mode;
        ui.horizontal_wrapped(|ui|{
            ui.selectable_value(&mut self.assembly_state.instances.mode,false,crate::localize::tr(ui.ctx(),"设计构件定位"));
            ui.selectable_value(&mut self.assembly_state.instances.mode,true,crate::localize::tr(ui.ctx(),"独立实例装配"));
        });
        if was!=self.assembly_state.instances.mode&&self.instance_pattern_pending(){self.assembly_state.instances.mode=was;self.notify("先取消或确认阵列/镜像",true);}
        if was!=self.assembly_state.instances.mode{self.vp.fit_next=true;self.vp.context_menu_entity=None;if self.assembly_state.instances.mode{self.selected_id=None;}}
        if self.assembly_state.instances.mode{self.instance_panel(ui);return;}
        let mut page=self.sidebar.pages[5].min(2);
        let nodes=[crate::compact_ui::TreeEntry::new(0,"定位与配合",SwIcon::TreePart),crate::compact_ui::TreeEntry::new(1,"干涉检查",SwIcon::ProbeSensor),crate::compact_ui::TreeEntry::new(2,"视图与运输",SwIcon::TreeFolder)];
        crate::compact_ui::tree(ui,"装配",&nodes,&mut page);self.sidebar.pages[5]=page;ui.separator();


        Frame::none()
            .fill(Color32::from_rgb(233, 240, 250))
            .inner_margin(Margin::symmetric(6.0, 4.0))
            .rounding(Rounding::same(3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new(crate::localize::tr(ui.ctx(),"✓ 刷新校验")).strong().color(SW_OK))
                        .clicked()
                    {
                        self.refresh_document();
                        self.run_review();
                    }
                    ui.label(RichText::new(crate::localize::tr(ui.ctx(),"Assembly 装配管理")).strong().size(11.5));
                });
            });
        ui.add_space(4.0);

        let sel_ent = self
            .selected_id
            .and_then(|id| self.doc.entities.iter().find(|e| e.id == id).cloned());

        if page==0{
        Self::group_box(ui, crate::localize::tr(ui.ctx(),"1. 装配配合 (SOLIDWORKS Mates)"), |ui| {
            let a_name = sel_ent
                .as_ref()
                .map(|e| e.name.clone())
                .unwrap_or_else(|| "请先选中构件 A".into());
            ui.label(
                RichText::new(crate::localize::tr_message(ui.ctx(),format!("构件 A: {a_name}")))
                    .strong()
                    .size(10.5),
            );

            let state = &mut self.assembly_state;
            let name = self
                .doc
                .entities
                .iter()
                .find(|e| Some(e.id) == state.partner && Some(e.id) != self.selected_id)
                .map(|e| e.name.as_str())
                .unwrap_or("请选择");
            egui::ComboBox::from_id_salt("asm_partner_cb")
                .width(235.)
                .selected_text(crate::localize::tr_message(ui.ctx(),format!("构件 B: {name}")))
                .show_ui(ui, |ui| {
                    for e in self
                        .doc
                        .entities
                        .iter()
                        .filter(|e| Some(e.id) != self.selected_id)
                    {
                        ui.selectable_value(
                            &mut state.partner,
                            Some(e.id),
                            format!("{} · {} · {:.8}", e.storey, e.name, e.id.to_string()),
                        );
                    }
                });
            ui.label(crate::localize::tr(ui.ctx(),"沿全局轴定位与真实对面配合（B固定参考）"));
            ui.indent("axis_placement", |ui| {
                ui.small(crate::localize::tr(ui.ctx(),"单轴平移 · 实心矩形面")).on_hover_text(crate::localize::tr(ui.ctx(),"其他两轴投影需重叠；详见指南"));
                ui.checkbox(&mut self.assembly_state.connect,crate::localize::tr(ui.ctx(),"确认时同时建立稳定轴向面配合"));
                ui.horizontal_wrapped(|ui| {
                    for (i, label) in ["+X", "−X", "+Y", "−Y", "+Z", "−Z"].iter().enumerate()
                    {
                        ui.selectable_value(&mut self.assembly_state.face, i, *label);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(crate::localize::tr(ui.ctx(),"间距 mm"));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.assembly_state.offset)
                            .desired_width(80.),
                    );
                    if crate::icons::action_button(ui,crate::icons::SwIcon::Move,"预览定位",true,false).clicked() {
                        self.assembly_state.preview = None;
                        match self.prepare_move() {
                            Ok(m) => self.assembly_state.preview = Some(m),
                            Err(e) => self.notify(e, true),
                        }
                    }
                });
                let preview_current=self.assembly_preview_current();
                if let Some(m) = &self.assembly_state.preview {
                    if !preview_current{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"预览来源/输入已变化，须重新预览；将不显示候选位置。"));}
                    ui.label(crate::localize::tr_message(ui.ctx(),format!(
                        "位移 {} mm · A相交/候选数 {} → {} · 关联配合 {} 条",
                        m.delta.to_decimal_mm(),
                        m.before,
                        m.after,
                        m.mates
                    )));
                    ui.label(crate::localize::tr_message(ui.ctx(),format!("确认后 A原点：{} / {} / {} mm",m.origin.x.to_decimal_mm(),m.origin.y.to_decimal_mm(),m.origin.z.to_decimal_mm())));
                    if m.connect{ui.small(crate::localize::tr(ui.ctx(),"建立轴向相对面约束；单轴定位，不是通用装配约束求解。"));}else{ui.small(crate::localize::tr(ui.ctx(),"仅包围盒轴向定位，不新增面配合。"));}
                    if !m.conflicts.is_empty(){for e in &m.conflicts{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));}}
                    ui.small(crate::localize::tr_message(ui.ctx(),format!("模型输入 SHA-256 {}…",&m.source_digest[..12])));
                    if crate::icons::action_button(ui,SwIcon::CheckOk,if m.connect{"确认定位与配合"}else{"确认平移"},preview_current&&m.conflicts.is_empty(),false).clicked() {
                        if let Err(e) = self.commit_move() {
                            self.notify(e, true)
                        }
                    }
                    if crate::icons::action_button(ui,crate::icons::SwIcon::ClearX,"取消定位",true,false).clicked() {
                        self.assembly_state.preview = None;
                    }
                }
            });
            egui::ComboBox::from_id_salt("asm_mate_kind_cb")
                .width(235.0)
                .selected_text(crate::localize::tr(ui.ctx(),self.assembly_state.draft_kind.label()))
                .show_ui(ui, |ui| {
                    for k in MateKind::ALL {
                        ui.selectable_value(&mut self.assembly_state.draft_kind, k, crate::localize::tr(ui.ctx(),k.label()));
                    }
                });

            if self.assembly_state.draft_kind == MateKind::Distance {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::localize::tr(ui.ctx(),"净距 (mm):")).size(10.5));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.assembly_state.draft_distance_mm)
                            .desired_width(90.0),
                    );
                });
            }

            ui.small(crate::localize::tr(ui.ctx(),"净距检查（不移动）"));
            if crate::icons::action_button(ui,SwIcon::ClearanceCheck,"+ 添加净距检查条件",true,false).clicked() {
                if let (Some(a), Some(b)) = (
                    sel_ent.as_ref(),
                    self.doc
                        .entities
                        .iter()
                        .find(|e| Some(e.id) == self.assembly_state.partner),
                ) {
                    let kind = self.assembly_state.draft_kind;
                    let dist = self.assembly_state.draft_distance_mm.clone();
                    if a.locked_by.is_some()||b.locked_by.is_some(){self.notify("构件被锁定，不能新增配合",true);}
                    else if kind!=MateKind::Distance{self.notify("仅最小净距检查可直接添加；重合请使用上述轴向面对面配合",true);}
                    else {match AssemblyState::add_mate(&mut self.doc.mates, a, b, kind, &dist) {
                        Ok(msg) => {
                            self.invalidate_assembly_review();self.recompute_all();
                            self.notify(msg, false);
                        }
                        Err(err) => self.notify(err, true),
                    }}
                } else {
                    self.notify("请先选中构件 A 和 B", true);
                }
            }

            if !self.doc.mates.is_empty() {
                ui.separator();
                let mut action=None;
                for (idx,m) in self.doc.mates.iter().enumerate(){
                    let a=self.doc.entities.iter().find(|e|e.id==m.entity_a_id);
                    let b=self.doc.entities.iter().find(|e|e.id==m.entity_b_id);
                    let editable=a.is_none_or(|e|e.locked_by.is_none())&&b.is_none_or(|e|e.locked_by.is_none());
                    ui.horizontal_wrapped(|ui|{
                        let mut suppressed=m.suppressed;
                        ui.add_enabled_ui(editable,|ui|{
                            if ui.checkbox(&mut suppressed,crate::localize::tr(ui.ctx(),crate::localize::tr(ui.ctx(),"暂停"))).changed(){action=Some((idx,Some(suppressed)));}
                            if crate::icons::action_button(ui,SwIcon::Trash,"× 删除",true,false).clicked(){action=Some((idx,None));}
                        });
                        let label=if let Some(axis)=&m.axis{format!("轴向 {} / {} mm · ID {}…",["+X","−X","+Y","−Y","+Z","−Z"].get(axis.face as usize).unwrap_or(&"?"),axis.gap_mm,&axis.id.to_string()[..8])}else{format!("旧检查 {} {:?}",crate::localize::tr(ui.ctx(),m.kind.label()),m.distance_mm)};
                        ui.label(crate::localize::tr_message(ui.ctx(),label));
                        ui.label(format!("{} ↔ {}",a.map(|e|e.name.as_str()).unwrap_or(crate::localize::tr(ui.ctx(),"缺失A")),b.map(|e|e.name.as_str()).unwrap_or(crate::localize::tr(ui.ctx(),"缺失B"))));
                        if m.suppressed{ui.colored_label(SW_MUTED,crate::localize::tr(ui.ctx(),"已暂停"));}
                        else if let (Some(a),Some(b))=(a,b){match mate_status(a,b,m){Ok(msg)=>{ui.colored_label(SW_OK,crate::localize::tr_message(ui.ctx(),msg));},Err(e)=>{ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),e));}}}
                        else{ui.colored_label(SW_ERR,crate::localize::tr(ui.ctx(),"引用失效"));}
                    });
                }
                if let Some((idx,suppressed))=action{
                    if let Err(e)=self.edit_mate_record(idx,suppressed){self.notify(e,true);}
                }
            }
        });
        }

        if page==1{if let (Some(a),Some(b))=(sel_ent.as_ref(),self.doc.entities.iter().find(|e|Some(e.id)==self.assembly_state.partner&&Some(e.id)!=self.selected_id)){
            Self::group_box(ui,crate::localize::tr(ui.ctx(),"A/B 实体校核（当前几何）"),|ui|{
                let p=spatial_pair(a,b);
                ui.label(crate::localize::tr(ui.ctx(),p.basis.label()));
                ui.label(format!("{} {} m³",crate::localize::tr(ui.ctx(),if p.basis==SpatialBasis::BoundsOnly{"重叠体积上界"}else{"体积相交"}),p.overlap_volume_m3));
                ui.label(format!("{} {} mm",crate::localize::tr(ui.ctx(),if p.basis==SpatialBasis::BoundsOnly{"净距下界"}else{"最小净距"}),p.clearance_mm.round_dp(6)));
                ui.small(crate::localize::tr_message(ui.ctx(),&p.detail));
            });
        }
        }
        if page==1{
        Self::group_box(ui, crate::localize::tr(ui.ctx(),"2. 实体干涉与包围盒候选"), |ui| {
            let clashes = self.constraints.clashes.clone();
            if let Some(check)=self.constraints.checks.iter().find(|c|c.id=="chk-spatial-clash"&&!c.passed){ui.colored_label(SW_ERR,crate::localize::tr_message(ui.ctx(),&check.actual_value));}
            if crate::icons::action_button(ui,SwIcon::ExportArrow,"导出装配检查 JSON",true,false).clicked(){self.export_assembly_report();}
            if clashes.is_empty() {
                ui.label(
                    RichText::new(crate::localize::tr(ui.ctx(),"已建模范围内未检测相交/候选；须查未支持几何与输入"))
                        .color(SW_OK)
                        .size(10.5),
                );
            } else {
                let hard = clashes
                    .iter()
                    .filter(|c| c.severity == "HARD_CLASH")
                    .count();
                ui.label(
                    RichText::new(crate::localize::tr_message(ui.ctx(),format!("检出 {} 对相交/候选（同时存在 {hard}）", clashes.len())))
                        .strong()
                        .color(if hard > 0 { SW_ERR } else { SW_BLUE })
                        .size(10.5),
                );
                let mut focus_id: Option<Uuid> = None;
                for c in clashes.iter().take(6) {
                    let lbl = format!(
                        "[{} · {}] {} × {} ({} m³)",
                        crate::localize::tr(ui.ctx(),if c.severity == "HARD_CLASH" {"同时存在"} else {"时序错开"}),
                        crate::localize::tr(ui.ctx(),c.basis.label()),
                        c.entity_a_name.chars().take(10).collect::<String>(),
                        c.entity_b_name.chars().take(10).collect::<String>(),
                        c.overlap_volume_m3
                    );
                    if ui
                        .selectable_label(false, RichText::new(lbl).size(10.0))
                        .clicked()
                    {
                        focus_id = Some(c.entity_a_id);
                    }
                }
                if let Some(id) = focus_id {
                    self.selected_id = Some(id);
                    self.notify("已定位碰撞构件", false);
                }
            }
        });
        }

        if page==2{
        Self::group_box(ui, crate::localize::tr(ui.ctx(),"3. 爆炸视图与 DfMA 40ft 包络"), |ui| {
            ui.checkbox(&mut self.vp.exploded_view, crate::localize::tr(ui.ctx(),"展开爆炸视图 (Exploded View)"));
            ui.checkbox(&mut self.vp.section_view_enabled, crate::localize::tr(ui.ctx(),"剖面视图 (Section Cut)"));
            ui.checkbox(&mut self.vp.show_ref_planes, crate::localize::tr(ui.ctx(),"显示装配基准面"));
            ui.separator();
            let dfma = &self.constraints.dfma_reports;
            if dfma.is_empty() {
                ui.label(
                    RichText::new(crate::localize::tr(ui.ctx(),"当前无待校核的 DfMA 模块化构件"))
                        .size(10.0)
                        .color(SW_MUTED),
                );
            } else {
                for r in dfma.iter().take(4) {
                    let col = if r.fits_40ft_hc_container {
                        SW_OK
                    } else {
                        SW_ERR
                    };
                    let badge = if r.fits_40ft_hc_container {
                        "✓ 40ft 合规"
                    } else {
                        "× 超限"
                    };
                    ui.label(
                        RichText::new(format!(
                            "{badge} · {} ({}×{}×{} mm)",
                            r.assembly_group,
                            r.envelope_length_mm,
                            r.envelope_width_mm,
                            r.envelope_height_mm
                        ))
                        .size(10.0)
                        .color(col),
                    );
                }
            }
        });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn assembly_state_adds_valid_mates_and_rejects_self_mate() {
        let mut mates = Vec::new();
        let doc = seed::build_seed_project();
        let a = &doc.entities[0];
        let b = &doc.entities[1];

        assert!(AssemblyState::add_mate(&mut mates, a, a, MateKind::Coincident, "0").is_err());
        assert!(AssemblyState::add_mate(&mut mates, a, b, MateKind::Distance, "-10").is_err());
        assert!(AssemblyState::add_mate(&mut mates, a, b, MateKind::Distance, "850").is_ok());
        assert_eq!(mates.len(), 1);
        assert_eq!(mates[0].distance_mm, Some(dec!(850)));
    }
}

#[test]
fn persisted_distance_mate_review_and_suppression() {
    let mut a = EngCraftDesktopApp::initial();
    let x = &a.doc.entities[0];
    let y = &a.doc.entities[1];
    AssemblyState::add_mate(&mut a.doc.mates, x, y, MateKind::Distance, "99999999").unwrap();
    assert!(AssemblyState::add_mate(&mut a.doc.mates, y, x, MateKind::Distance, "1").is_err());
    let bytes = pack_ecp_bundle(&a.export_snapshot()).unwrap();
    a.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);
    assert_eq!(a.doc.mates.len(), 1);
    a.run_review();
    assert!(a.manager.review.take().unwrap().csv().contains("低于要求"));
    a.doc.mates[0].suppressed = true;
    a.run_review();
    assert!(!a.manager.review.take().unwrap().csv().contains("低于要求"));
}

#[derive(Clone, Debug, PartialEq)]
struct Move {
    revision: u32,
    a: Uuid,
    b: Uuid,
    face: usize,
    delta: FixedLength,
    origin: eng_core::FixedPoint3D,
    before: usize,
    after: usize,
    mates: usize,
    source_digest:String,connect:bool,gap_mm:Decimal,conflicts:Vec<String>,
}
impl EngCraftDesktopApp {
    pub(super) fn invalidate_assembly_review(&mut self){
        for i in [5,6,9,10]{
            if self.doc.workflow.steps[i]==eng_bundle::StepStatus::Done{self.doc.workflow.steps[i]=eng_bundle::StepStatus::Pending;self.doc.workflow.needs_review[i]=true;}
        }
    }
    pub(super) fn assembly_ready(&self)->Result<(),String>{
        if self.instance_mode(){return self.independent_assembly_ready();}
        if !self.doc.assembly_instances.layout.is_empty(){return Err("工程存在独立实例布局，切换独立实例空间完成复核".into());}
        if self.assembly_state.preview.is_some(){return Err("尚有未确认/取消的装配定位预览".into());}
        if self.doc.entities.len()<2{return Err("不足两个构件可进行装配检查，可明确跳过".into());}
        if !self.constraints.checks.iter().any(|c|c.id=="chk-spatial-clash"&&c.passed){return Err("有同时存在干涉、未证实候选或无效输入，须复核后才能标记装配完成".into());}
        let mut ids=std::collections::BTreeSet::new();
        for m in self.doc.mates.iter().filter(|m|!m.suppressed){
            if let Some(axis)=&m.axis{if !ids.insert(axis.id){return Err("重复的轴向配合ID".into());}}
            let a=self.doc.entities.iter().find(|e|e.id==m.entity_a_id).ok_or("配合A引用失效")?;
            let b=self.doc.entities.iter().find(|e|e.id==m.entity_b_id).ok_or("配合B引用失效")?;
            mate_status(a,b,m)?;
        }
        Ok(())
    }
    fn assembly_source_digest(&self)->Result<String,String>{
        Ok(eng_bundle::sha256_bytes(&serde_json::to_vec(&serde_json::to_value((&self.doc.entities,&self.doc.mates)).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?))
    }
    fn assembly_preview_current(&self)->bool{
        let s=&self.assembly_state;
        s.preview.as_ref().is_some_and(|m|m.revision==self.doc.revision&&Some(m.a)==self.selected_id&&Some(m.b)==s.partner&&m.face==s.face&&m.connect==s.connect&&Decimal::from_str(s.offset.trim()).is_ok_and(|v|v==m.gap_mm)&&self.assembly_source_digest().is_ok_and(|d|d==m.source_digest))
    }
    pub(super) fn assembly_preview_scene(&self)->Option<Vec<EngineeringEntity>>{
        if self.active_module!=ModuleId::Assembly||!self.assembly_preview_current(){return None;}
        let m=self.assembly_state.preview.as_ref()?;
        let mut scene=self.doc.entities.clone();scene.iter_mut().find(|e|e.id==m.a)?.origin=m.origin;
        Some(scene)
    }
    fn edit_mate_record(&mut self,idx:usize,suppress:Option<bool>)->Result<(),String>{
        if self.cad_active(){return Err("先应用或取消CAD工作".into());}
        let m=self.doc.mates.get(idx).ok_or("配合已不存在")?;
        let a=self.doc.entities.iter().find(|e|e.id==m.entity_a_id);let b=self.doc.entities.iter().find(|e|e.id==m.entity_b_id);
        if [a,b].iter().flatten().any(|e|e.locked_by.is_some()){return Err("配合引用构件被锁定".into());}
        if suppress==Some(false){mate_status(a.ok_or("A缺失")?,b.ok_or("B缺失")?,m)?;}
        let prior=self.doc.mates.clone();
        let anchor=self.doc.entities.iter().position(|e|e.id==m.entity_a_id||e.id==m.entity_b_id).map(|i|(i,self.doc.entities[i].clone()));
        if let Some(v)=suppress{self.doc.mates[idx].suppressed=v;}else{self.doc.mates.remove(idx);}
        if let Some((i,old))=anchor{self.remember_model_and_mates(i,vec![old],self.selected_id,prior);}
        self.assembly_state.preview=None;self.invalidate_assembly_review();self.recompute_all();Ok(())
    }
    fn export_assembly_report(&mut self){
        self.refresh_document();
        let Ok(digest)=self.assembly_source_digest()else{self.notify("无法序列化装配来源",true);return;};
        let statuses=self.doc.mates.iter().map(|m|{
            let a=self.doc.entities.iter().find(|e|e.id==m.entity_a_id);let b=self.doc.entities.iter().find(|e|e.id==m.entity_b_id);
            let status=if m.suppressed{"暂停".into()}else if let (Some(a),Some(b))=(a,b){match mate_status(a,b,m){Ok(s)=>s,Err(e)=>format!("待复核：{e}")}}else{"无效引用".into()};
            serde_json::json!({"mate":m,"status":status})
        }).collect::<Vec<_>>();
        let pair=self.selected_id.and_then(|id|self.doc.entities.iter().find(|e|e.id==id)).zip(self.assembly_state.partner.and_then(|id|self.doc.entities.iter().find(|e|e.id==id))).filter(|(a,b)|a.id!=b.id)
            .map(|(a,b)|serde_json::json!({"entity_a":a.id,"entity_b":b.id,"result":spatial_pair(a,b)}));
        let report=serde_json::json!({"project":self.doc.project_id,"revision":self.doc.revision,"source_sha256":digest,"method":"spatial-v1: exact solid boxes; bounded layered polygon numerical; otherwise AABB candidate. Not general B-rep or certification.","mates":statuses,"selected_pair":pair,"clashes":self.constraints.clashes,"spatial_check":self.constraints.checks.iter().find(|c|c.id=="chk-spatial-clash")});
        match serde_json::to_vec_pretty(&report){Ok(bytes)=>self.save_export_file(&format!("assembly-r{}-{}.json",self.doc.revision,&digest[..12]),&bytes),Err(e)=>self.notify(e.to_string(),true)}
    }
    fn prepare_move(&self) -> Result<Move, String> {
        let state = &self.assembly_state;
        if self.cad_active(){return Err("先确认或取消当前CAD工作".into());}
        if state.face>=6{return Err("无效全局轴向".into());}
        let get = |id| {
            self.doc
                .entities
                .iter()
                .find(|e| Some(e.id) == id)
                .ok_or("请先选择有效的 A 和 B")
        };
        let a = get(self.selected_id)?;
        let b = get(state.partner)?;
        if a.id == b.id {
            return Err("A 与 B 必须不同".into());
        }
        if self.doc.model_features.iter().any(|f|f.applied&&f.outputs.iter().any(|o|o.entity_id==a.id)){
            return Err("该构件受CAD特征历史驱动；独立装配实例变换尚未实现，不能篡改已应用特征原点".into());
        }
        if a.locked_by.is_some() || a.property_overrides.contains_key("custom.固定坐标") {
            return Err("构件 A 已锁定或固定".into());
        }
        let axis = state.face / 2;
        let bindings = &a.param_bindings;
        if [&bindings.x_expr, &bindings.y_expr, &bindings.z_expr][axis].is_some() {
            return Err("该轴由参数方程控制".into());
        }
        let d = Decimal::from_str(state.offset.trim()).map_err(|_| "请输入非负毫米数")?;
        if d < Decimal::ZERO || d > dec!(1000000000) {
            return Err("间距超出范围".into());
        }
        let gap = FixedLength::from_decimal_mm(d).map_err(|e| e.to_string())?;
        if gap.to_decimal_mm()!=d{return Err("间距必须可精确表达为整数纳米，不自动舍入".into());}
        let coord = |p: eng_core::FixedPoint3D| [p.x, p.y, p.z][axis];
        if [a,b].iter().any(|e|[e.dims.length,e.dims.width,e.dims.height].iter().any(|d|d.as_nm()<=0)||eng_core::ExactBBox3D::from_origin_and_dims(e.origin,e.dims).is_err()){return Err("构件外界无效，不能定位".into());}
        let (aa, bb) = (a.bbox(), b.bbox());
        let delta = if state.face % 2 == 0 {
            coord(bb.max)
                .checked_add(gap)
                .and_then(|v| v.checked_sub(coord(aa.min)))
        } else {
            coord(bb.min)
                .checked_sub(gap)
                .and_then(|v| v.checked_sub(coord(aa.max)))
        }
        .map_err(|e| e.to_string())?;
        if delta.as_nm() == 0 && !state.connect {return Err("已在目标位置".into());}
        let mut shift = [FixedLength::ZERO; 3];
        shift[axis] = delta;
        let origin = a
            .origin
            .translate(shift[0], shift[1], shift[2])
            .map_err(|e| e.to_string())?;
        let mut moved=a.clone();moved.origin=origin;
        let count=|e:&EngineeringEntity|{
            self.doc.entities.iter().filter(|b|b.id!=e.id&&e.bbox().intersects_strict(&b.bbox())).filter(|b|{
                let p=spatial_pair(e,b);p.basis==SpatialBasis::BoundsOnly||p.overlap_volume_m3>Decimal::ZERO
            }).map(|b|b.id).collect::<std::collections::BTreeSet<_>>()
        };
        let before=count(a);let after=count(&moved);
        let mut conflicts=vec![];
        let relevant:Vec<_>=self.doc.mates.iter().filter(|m|!m.suppressed&&(m.entity_a_id==a.id||m.entity_b_id==a.id)).collect();
        for m in &relevant{
            let get=|id|if id==a.id{Some(&moved)}else{self.doc.entities.iter().find(|e|e.id==id)};
            match (get(m.entity_a_id),get(m.entity_b_id)){
                (Some(aa),Some(bb))=>if let Err(e)=mate_status(aa,bb,m){conflicts.push(format!("已有有效配合无法保持：{e}"));},
                _=>conflicts.push("已有配合引用缺失，请先修复或暂停".into()),
            }
        }
        if state.connect{
            if b.locked_by.is_some(){conflicts.push("参考构件 B 已锁定，不能新增关系".into());}
            let rel=AxisMate{id:Uuid::nil(),face:state.face as u8,gap_mm:gap.to_decimal_mm()};
            if let Err(e)=axis_mate_check(&moved,b,&rel){conflicts.push(e);}
            if self.doc.mates.iter().any(|m|m.axis.as_ref().is_some_and(|r|r.face/2==rel.face/2)&&((m.entity_a_id==a.id&&m.entity_b_id==b.id)||(m.entity_b_id==a.id&&m.entity_a_id==b.id))){conflicts.push("同一对构件同轴已有关系，请先删除旧关系".into());}
            if after.difference(&before).next().is_some(){conflicts.push("新位置引入新的相交/未证实候选；请先协调".into());}
        }
        let source_digest=self.assembly_source_digest()?;
        Ok(Move {
            revision: self.doc.revision,
            a: a.id,
            b: b.id,
            face: state.face,
            delta,
            origin,
            before:before.len(),after:after.len(),mates:relevant.len(),
            source_digest,connect:state.connect,gap_mm:gap.to_decimal_mm(),conflicts,
        })
    }
    fn commit_move(&mut self) -> Result<(), String> {
        let m = self.assembly_state.preview.take().ok_or("请先预览")?;
        if self.prepare_move()? != m {return Err("选择、参数、源几何或修订已变化，请重新预览".into());}
        if !m.conflicts.is_empty(){return Err(format!("未提交：{}",m.conflicts.join("；")));}
        let i = self
            .doc
            .entities
            .iter()
            .position(|e| e.id == m.a)
            .ok_or("构件已删除")?;
        let old = self.doc.entities[i].clone();
        let mates_before=self.doc.mates.clone();
        let b=self.doc.entities.iter().find(|e|e.id==m.b).ok_or("参考构件已删除")?.clone();
        self.doc.entities[i].origin=m.origin;
        if m.connect{
            self.doc.mates.push(AssemblyMate{entity_a_id:m.a,entity_a_name:old.name.clone(),entity_b_id:m.b,entity_b_name:b.name.clone(),kind:if m.gap_mm==Decimal::ZERO{MateKind::Coincident}else{MateKind::Distance},distance_mm:Some(m.gap_mm),suppressed:false,axis:Some(AxisMate{id:Uuid::new_v4(),face:m.face as u8,gap_mm:m.gap_mm})});
            self.remember_model_and_mates(i,vec![old],self.selected_id,mates_before);
        }else{self.remember_model(i,vec![old],self.selected_id);}

        self.invalidate_assembly_review();self.recompute_all();
        self.vp.fit_next = true;
        self.notify(if m.connect{"已原子确认定位及轴向配合，可撤销/重做"}else{"已完成沿轴定位，可通过编辑菜单撤销"}, false);
        Ok(())
    }
}
pub(super) fn mate_status(a:&EngineeringEntity,b:&EngineeringEntity,m:&AssemblyMate)->Result<String,String>{
    if a.id==b.id||a.id!=m.entity_a_id||b.id!=m.entity_b_id{return Err("配合的构件身份无效".into());}
    if let Some(axis)=&m.axis{
        if axis.id.is_nil()||m.distance_mm!=Some(axis.gap_mm)||m.kind!=if axis.gap_mm==Decimal::ZERO{MateKind::Coincident}else{MateKind::Distance}{return Err("轴向关系记录不一致".into());}
        return axis_mate_check(a,b,axis).map(|d|format!("轴向配合成立：{d} mm"));
    }
    if m.kind==MateKind::Distance{
        let d=m.distance_mm.filter(|v|*v>=Decimal::ZERO).ok_or("净距参数无效")?;
        let p=spatial_pair(a,b);
        let safe_gap=if p.basis==SpatialBasis::LayeredPolygon{(p.clearance_mm-dec!(0.002)).max(Decimal::ZERO)}else{p.clearance_mm};
        if safe_gap>=d&&(d>Decimal::ZERO||(p.basis!=SpatialBasis::BoundsOnly&&p.overlap_volume_m3==Decimal::ZERO)){return Ok(format!("{} {} mm ≥ {d} mm",if p.basis==SpatialBasis::BoundsOnly{"包围盒净距下界"}else{"实际模型净距"},p.clearance_mm));}
        return Err(format!("{} {} mm，低于要求 {d} mm 或未证实正净距",p.basis.label(),p.clearance_mm));
    }
    Err("旧式关系没有稳定的面/轴引用，需人工复核".into())
}

#[test]
fn positioning_uses_ids_and_checks_preview() {
    let mut a = EngCraftDesktopApp::initial();
    let first = a.doc.entities[0].id;
    let second = a.doc.entities[1].id;
    a.selected_id = Some(first);
    a.assembly_state.partner = Some(second);
    a.doc.entities.swap(0, 1);
    a.doc.entities[1].param_bindings.x_expr = None;
    a.assembly_state.offset = "125.25".into();
    let old = a.doc.entities[1].clone();
    let rev = a.doc.revision;
    a.assembly_state.preview = Some(a.prepare_move().unwrap());
    assert_eq!(a.doc.entities[1], old);
    a.assembly_state.offset = "125.5".into();
    assert!(a.commit_move().is_err());
    assert_eq!(a.doc.revision, rev);
    a.assembly_state.preview = Some(a.prepare_move().unwrap());
    a.commit_move().unwrap();
    let x = a.doc.entities[1]
        .bbox()
        .min
        .x
        .checked_sub(a.doc.entities[0].bbox().max.x)
        .unwrap();
    assert_eq!(x.to_decimal_mm(), dec!(125.5));
    a.context_history(false);
    assert_eq!(a.doc.entities[1], old);
}

#[cfg(test)]
mod assembly_acceptance{
    use super::*;
    fn part(name:&str,x:i128,y:i128,z:i128,w:i128,d:i128,h:i128)->EngineeringEntity {
        let mut e=seed::build_seed_project().entities[1].clone();e.id=Uuid::new_v4();e.name=name.into();
        e.category=EntityCategory::BimSlab;e.origin=FixedPoint3D{x:FixedLength::from_mm(x),y:FixedLength::from_mm(y),z:FixedLength::from_mm(z)};
        e.dims=ExactDimension3D::from_mm(w,d,h);e.cylinder=None;e.openings.clear();e.property_overrides.clear();e.param_bindings=Default::default();e.locked_by=None;e.classification=TagClassification::Draft;e
    }
    fn ring()->EngineeringEntity{
        let mut e=part("合成带孔层体 1000×1000×100",0,0,0,1000,1000,100);
        e.category=EntityCategory::SketchExtrusion;
        e.property_overrides.insert("engcraft.profile.v1".into(),r#"[{"lo":0,"hi":100,"area":[{"exterior":[{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":1000},{"x":0,"y":1000},{"x":0,"y":0}],"interiors":[[{"x":200,"y":200},{"x":200,"y":800},{"x":800,"y":800},{"x":800,"y":200},{"x":200,"y":200}]]}]}]"#.into());
        e.property_overrides.insert("cad.volume_m3".into(),"0.064".into());e
    }
    fn click(a:&mut EngCraftDesktopApp,label:&str){
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);
        let run=|a:&mut EngCraftDesktopApp,events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1400.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|a.assembly_panel(ui));});
        let _=run(a,vec![]);let out=run(a,vec![]);
        let pos=out.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains(t.pos)=>Some(t.pos+t.galley.size()*0.5),_=>None}).or_else(||crate::action_help::test_position(&ctx,label)).unwrap_or_else(||panic!("missing control {label}"));
        let _=run(a,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false]{let _=run(a,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
    }
    fn capture(a:&mut EngCraftDesktopApp,name:&str){
        let Some(dir)=std::env::var_os("ENGOS_ACCEPTANCE_CAPTURE")else{return};
        let ctx=egui::Context::default();install_solidworks_theme(&ctx);ctx.set_pixels_per_point(1.);
        let render=|a:&mut EngCraftDesktopApp|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1920.,1400.))),..Default::default()},|ctx|{
            a.top_bar(ctx);
            egui::SidePanel::left("asm-capture").exact_width(560.).show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|a.assembly_panel(ui));});
            egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx,|ui|{
                let preview=a.assembly_preview_scene();
                if preview.is_some(){ui.colored_label(SW_BLUE,crate::localize::tr(ui.ctx(),"装配定位预览（未提交）"));}
                let scene=preview.as_deref().unwrap_or(&a.doc.entities);
                show_viewport(ui,&mut a.vp,&a.doc.project_code,&a.doc.sketches,scene,&a.hidden_ids,&a.transparent_ids,scene.len(),a.selected_id,None,a.sim_result.as_ref(),None,None,true);
            });
        });
        for _ in 0..10{let _=render(a);}let out=render(a);
        let mesh=ctx.tessellate(out.shapes,out.pixels_per_point);let font=ctx.fonts(|f|f.image());
        let pixels:Vec<u8>=font.srgba_pixels(None).flat_map(|c|c.to_array()).collect();
        let meshes:Vec<_>=mesh.into_iter().map(|m|{
            let egui::epaint::Primitive::Mesh(v)=m.primitive else{panic!("capture requires vector mesh");};
            assert_eq!(v.texture_id,egui::TextureId::Managed(0));let vertices:Vec<_>=v.vertices.iter().map(|v|serde_json::json!([v.pos.x,v.pos.y,v.uv.x,v.uv.y,v.color.to_array()])).collect();
            serde_json::json!({"clip":[m.clip_rect.min.x,m.clip_rect.min.y,m.clip_rect.max.x,m.clip_rect.max.y],"vertices":vertices,"indices":v.indices})
        }).collect();let dir=std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();std::fs::write(dir.join(format!("{name}.rgba")),pixels).unwrap();
        std::fs::write(dir.join(format!("{name}.json")),serde_json::to_vec(&serde_json::json!({"size":[1920,1400],"atlas_size":font.size,"meshes":meshes})).unwrap()).unwrap();
    }
    #[test]
    fn exact_boxes_and_numerical_layer_hole_interference_clearance(){
        let a=ring();let mut b=part("合成块体 200×200×100",400,400,0,200,200,100);
        let p=spatial_pair(&a,&b);assert_eq!(p.basis,SpatialBasis::LayeredPolygon);assert_eq!(p.overlap_volume_m3,Decimal::ZERO);assert_eq!(p.clearance_mm,dec!(200));
        assert!(a.bbox().intersects_strict(&b.bbox()));assert!(eng_constraints::detect_clashes(&[a.clone(),b.clone()]).is_empty());
        let mut app=EngCraftDesktopApp::blank();app.doc.entities=vec![a.clone(),b.clone()];app.recompute_all();app.selected_id=Some(b.id);app.assembly_state.partner=Some(a.id);app.switch_module(ModuleId::Assembly);app.vp.orient([0,0,1]);capture(&mut app,"06A_hole_clear");
        b.origin.x=FixedLength::from_mm(100);
        let p=spatial_pair(&a,&b);assert_eq!(p.basis,SpatialBasis::LayeredPolygon);assert_eq!(p.overlap_volume_m3,dec!(0.002));assert_eq!(p.clearance_mm,Decimal::ZERO);
        let clashes=eng_constraints::detect_clashes(&[a.clone(),b.clone()]);assert_eq!(clashes.len(),1);assert_eq!(clashes[0].basis,SpatialBasis::LayeredPolygon);
        assert_eq!(a.bbox().intersection(&b.bbox()).unwrap().volume_m3(),dec!(0.004));
        app.doc.entities[1]=b.clone();app.refresh_document();capture(&mut app,"06A_hole_clash");
        let mut bad=a.clone();bad.property_overrides.insert("engcraft.profile.v1".into(),"[]".into());
        let p=spatial_pair(&bad,&b);assert_eq!(p.basis,SpatialBasis::BoundsOnly);assert_eq!(p.overlap_volume_m3,dec!(0.004));
        assert_eq!(eng_constraints::detect_clashes(&[bad.clone(),b.clone()])[0].basis,SpatialBasis::BoundsOnly);
        bad.origin.x=FixedLength::from_mm(-10000);app.doc.entities[0]=bad;app.refresh_document();
        assert!(app.constraints.clashes.is_empty());assert!(app.assembly_ready().is_err());
        let a=part("Box A",0,0,0,100,100,100);let mut b=part("Box B",50,0,0,100,100,100);
        assert_eq!(spatial_pair(&a,&b).overlap_volume_m3,dec!(0.0005));
        b.origin.x=FixedLength::from_mm(100);assert!(eng_constraints::detect_clashes(&[a.clone(),b.clone()]).is_empty());
        b.origin.x=FixedLength::from_mm(130);b.origin.y=FixedLength::from_mm(140);
        let p=spatial_pair(&a,&b);assert_eq!(p.basis,SpatialBasis::ExactSolidBoxes);assert_eq!(p.clearance_mm,dec!(50));
    }
    #[test]
    fn actual_axis_mate_preview_commit_undo_redo_and_reopen(){
        let mut app=EngCraftDesktopApp::blank();
        let a=part("A 待定位实心构件",0,0,0,1000,1000,1000);
        let b=part("B 基准实心构件",2000,0,0,1000,1000,1000);
        let c=part("C 独立构件",6000,0,0,1000,1000,1000);
        let ids=[a.id,b.id,c.id];app.doc.entities=vec![a.clone(),b.clone(),c.clone()];app.recompute_all();
        app.switch_module(ModuleId::Assembly);app.selected_id=Some(a.id);app.assembly_state.partner=Some(b.id);app.assembly_state.connect=true;app.assembly_state.offset="125.25".into();
        let rev=app.doc.revision;click(&mut app,"预览定位");assert_eq!(app.doc.revision,rev);assert_eq!(app.doc.entities[0],a);assert!(app.doc.mates.is_empty());
        assert_eq!(app.assembly_state.preview.as_ref().unwrap().delta.to_decimal_mm(),dec!(3125.25));assert_eq!(app.assembly_preview_scene().unwrap()[0].origin.x.to_decimal_mm(),dec!(3125.25));capture(&mut app,"06A_axis_preview");
        // Source mutation without revision invalidates fingerprint, even same dimensions.
        app.doc.entities[1].name="B 已修改".into();assert!(app.assembly_preview_scene().is_none());assert!(app.commit_move().is_err());assert!(app.doc.mates.is_empty());assert_eq!(app.doc.entities[0],a);
        app.doc.entities[1]=b.clone();click(&mut app,"预览定位");click(&mut app,"确认定位与配合");
        assert_eq!(app.doc.entities[0].origin.x.to_decimal_mm(),dec!(3125.25));assert_eq!(app.doc.entities[1],b);
        assert_eq!(app.doc.mates.len(),1);let mate=app.doc.mates[0].clone();let mid=mate.axis.as_ref().unwrap().id;
        assert_eq!(axis_mate_check(&app.doc.entities[0],&app.doc.entities[1],mate.axis.as_ref().unwrap()).unwrap(),dec!(125.25));
        assert_eq!(eng_qto::measure_entity_exact(&app.doc.entities[0]).net_volume_m3,eng_qto::measure_entity_exact(&a).net_volume_m3);
        capture(&mut app,"06A_axis_committed");
        app.context_history(false);assert_eq!(app.doc.entities[0],a);assert!(app.doc.mates.is_empty());
        app.context_history(true);assert_eq!(app.doc.mates[0].axis.as_ref().unwrap().id,mid);assert_eq!(app.doc.entities[0].origin.x.to_decimal_mm(),dec!(3125.25));
        // New incompatible move is blocked by the existing active relative constraint.
        app.assembly_state.partner=Some(c.id);app.assembly_state.offset="100".into();app.assembly_state.connect=false;
        click(&mut app,"预览定位");assert!(!app.assembly_state.preview.as_ref().unwrap().conflicts.is_empty());capture(&mut app,"06A_conflict_blocked");
        let committed=app.doc.entities[0].clone();assert!(app.commit_move().is_err());assert_eq!(app.doc.entities[0],committed);assert_eq!(app.doc.mates.len(),1);
        app.doc.entities[0].locked_by=Some("test owner".into());assert!(app.prepare_move().is_err());app.doc.entities[0].locked_by=None;
        let bytes=pack_ecp_bundle(&app.export_snapshot()).unwrap();app.replace_document(unpack_ecp_bundle(&bytes).unwrap().1);
        assert_eq!(app.doc.mates[0].axis.as_ref().unwrap().id,mid);assert_eq!(app.doc.mates[0].entity_a_id,ids[0]);assert_eq!(app.doc.mates[0].entity_b_id,ids[1]);
        app.doc.entities.swap(0,1);
        assert!(mate_status(&app.doc.entities[1],&app.doc.entities[0],&app.doc.mates[0]).is_ok());
        app.doc.entities[0].origin.y=FixedLength::from_mm(5000);
        assert!(mate_status(&app.doc.entities[1],&app.doc.entities[0],&app.doc.mates[0]).is_err());app.run_review();
        assert!(app.manager.review.as_ref().unwrap().csv().contains("投影重叠"));assert!(app.assembly_ready().is_err());
        app.doc.workflow.steps[5]=eng_bundle::StepStatus::Done;app.edit_mate_record(0,Some(true)).unwrap();assert!(app.doc.mates[0].suppressed);assert_eq!(app.doc.workflow.steps[5],eng_bundle::StepStatus::Pending);
        assert!(app.edit_mate_record(0,Some(false)).is_err());assert!(app.doc.mates[0].suppressed);
        app.doc.entities[0].origin.y=FixedLength::ZERO;app.edit_mate_record(0,Some(false)).unwrap();assert!(!app.doc.mates[0].suppressed);
        let dir=std::env::temp_dir().join(format!("engos-06a-{}",Uuid::new_v4()));app.export_dir=dir.clone();
        app.selected_id=Some(ids[0]);app.assembly_state.partner=Some(ids[1]);let dg=app.assembly_source_digest().unwrap();
        app.export_assembly_report();let report:serde_json::Value=serde_json::from_slice(&std::fs::read(dir.join(format!("assembly-r{}-{}.json",app.doc.revision,&dg[..12]))).unwrap()).unwrap();
        assert_eq!(report["source_sha256"],dg);assert_eq!(report["mates"][0]["mate"]["axis"]["id"],mid.to_string());
        assert_eq!(report["selected_pair"]["result"]["basis"],"ExactSolidBoxes");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
