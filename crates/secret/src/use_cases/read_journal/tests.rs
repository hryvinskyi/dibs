use crate::model::*;
use crate::use_cases::testing::*;
use crate::use_cases::*;

#[test]
fn the_journal_comes_with_whether_it_holds_and_so_does_the_summary_of_an_item() {
    let machine = Machine::without_vault();
    let deps = machine.host(allowing(Scope::Once)).deps;
    let (read, summarise) = (ReadJournal::new(&deps), SummariseItem::new(&deps));
    let item = deploy().item.unwrap();
    let empty = read.execute().unwrap();
    assert_eq!((empty.entries.len(), empty.chain), (0, ChainState::Holds));
    assert_eq!(
        summarise.execute(&item).unwrap().summary,
        ItemSummary::default()
    );

    machine.vault.plant(&two_secrets(OLD_VALUE));
    let host = machine.host(allowing(Scope::Once));
    host.run(&deploy()).unwrap();
    machine.clock.advance(time::Duration::HOUR);
    host.set(UNUSED).unwrap();
    let reading = read.execute().unwrap();
    assert_eq!(
        (reading.entries.len(), reading.chain),
        (5, ChainState::Holds)
    );
    let times: Vec<_> = reading.entries.iter().map(|entry| entry.at).collect();
    assert_eq!(times[4] - times[3], time::Duration::HOUR);
    let whole = summarise.execute(&item).unwrap();
    assert_eq!(whole.chain, ChainState::Holds);
    assert_eq!(whole.summary.counts.values().sum::<u64>(), 4);

    let id = machine.document().id();
    machine.journal.fake().tamper(id, |text| {
        let second = text.iter().position(|byte| *byte == b'\n').unwrap() + 1;
        text.drain(..second);
    });
    let broken = ChainState::Broken { line: 1 };
    assert_eq!(read.execute().unwrap().chain, broken);
    assert_eq!(summarise.execute(&item).unwrap().chain, broken);
}
