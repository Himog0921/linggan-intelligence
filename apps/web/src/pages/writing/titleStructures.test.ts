import { describe, expect, it } from 'vitest';
import type { TitleNote } from './titleExamples';
import { rankStructures, structureAssets, structureTerms } from './titleStructures';

const note = (title:string, ref=title) => ({ title, ref, own:false, evaluation:'verified' }) as TitleNote;

describe('同行标题的可借写法',()=>{
  it('盘点沿用相同的结构识别和质量限制',()=>{
    const title='同一张卷子在家做得好，在学校做不好';
    const [row] = rankStructures([note(title)],'我的孩子试卷老是做不完');
    expect(row).toMatchObject(structureAssets(title)[0]!);
    expect(structureAssets(title+'，广告')).toEqual([]);
    expect(structureAssets(title+'…')).toEqual([]);
  });
  it('从原作提炼空槽，保留可追溯信息，不预填他人身份、地点或数字',()=>{
    const peer = note('我和大学导师聊了三小时成绩下滑的事','peer');
    const [row] = rankStructures([peer],'跟家长聊完才明白孩子为什么不爱阅读');
    expect(row).toMatchObject({...peer,pattern:'对谈切入'});
    expect(row?.template).toContain('【对象】');
    expect(row?.template).not.toMatch(/大学|导师|三小时/);
    expect(row?.hint).toContain('谁');
  });

  it('角色、地点、家庭限制和时间顺序各有对应原作，不只检查通用短语',()=>{
    const pool = [
      note('作为数学老师，我怎么带自己的孩子'),
      note('来到杭州后，我终于敢一个人带孩子了'),
      note('双职工家庭如何安排孩子的晚餐时间'),
      note('孩子放学后，先别急着检查作业'),
    ];
    expect(rankStructures(pool,'博士父母教不了儿子')[0]?.pattern).toBe('身份切入');
    expect(rankStructures(pool,'孩子转学后开始爱读书')[0]?.pattern).toBe('地方与转折');
    expect(rankStructures(pool,'下班太晚如何陪伴孩子')[0]?.pattern).toBe('家庭条件');
    expect(rankStructures(pool,'周一出门前，试着不催')[0]?.pattern).toBe('时点与缓手');
    expect(rankStructures(pool,'未命名稿件')).toEqual([]);
  });

  it('不让正文里顺带出现的一个例子盖过已知问题',()=>{
    const terms = structureTerms('三年级前怎样选择教辅。我们家昨天和朋友聊了三小时，换了老师后在家里写作业。');
    expect(terms).toContain('抓什么');
    expect(terms).not.toContain('聊了');
    expect(structureTerms('写字慢，老师说孩子要多抄写，妈妈破防后想调整方法')).toHaveLength(3);
    expect(structureTerms('')).toEqual([]);
  });

  it('拒绝模板空转、原作残句、失实承诺、推广及重复原作',()=>{
    const bad = ['别再抄写了，这样只做三遍就能解决','换老师了，要跟老师说孩子的情况吗？先',
      '其实我发现了，孩子总是这样的…','孩子写作业怎么办','培养孩子的三个诀窍',
      '双职工家庭安排学习的建议，私信领取','老师说，孩子最近不太好，因为'];
    expect(rankStructures(bad.map(t=>note(t)),'换老师，双职工家长怎么说孩子抄写的问题？')).toEqual([]);
    const same = note('我以为他不努力，结果是没看清题目');
    expect(rankStructures([same],same.title)).toEqual([]);
    expect(rankStructures([same,{...same,ref:'second'}],'笨孩子？我错怪儿子了')).toHaveLength(1);
  });

  it('同一写法优先取情境接近的原作，不把选题中的家校检查改成劝退',()=>{
    const rows=rankStructures([note('从忘记钥匙到愿意自己出门'),note('从写着哭到愿意动笔，娃的书写小记录')],
      '练字半年，孩子的书写终于有了进步');
    expect(rows[0]?.title).toContain('动笔');
    expect(rankStructures([note('老师说，你家孩子太特殊，我们管不了')],'幼儿园老师暗示去检查')).toEqual([]);
  });

  it('区分消息后的反应和具体尝试造成的转折',()=>{
    const pool=[note('确诊后我鼓起勇气给老师写了一封信'),note('换了方法后，孩子终于不用我吼了')];
    expect(rankStructures(pool,'拿到报告，儿子可能还有别的问题')[0]?.pattern).toBe('消息与反应');
    expect(rankStructures(pool,'换了课程后孩子自己动手做了')[0]?.pattern).toBe('尝试与转机');
  });
});
